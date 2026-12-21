// Sends RPCs directly to the socket of Orca's runtime.
// The `orca` CLI starts Electron / Node on every call, so one call takes 0.6–1.5 seconds, but
// an RPC to the socket returns in a few ms. The protocol is the one the CLI uses internally (one
// JSON per line) and is not a public API. It can change with Orca updates, so on failure the
// caller falls back to the CLI.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// The limit for a slow response. Orca sends keepalive lines while working, so it is extended on
// every read
const IO_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, PartialEq)]
pub struct Client {
    endpoint: PathBuf,
    auth_token: String,
    runtime_id: Option<String>,
}

impl Client {
    // Reads the socket and the auth token from the metadata Orca writes at startup
    pub fn load() -> Result<Client, String> {
        let path = metadata_path();
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("Cannot read {}: {}", path.display(), e))?;
        let metadata: Value = serde_json::from_str(&text)
            .map_err(|e| format!("Invalid JSON in {}: {}", path.display(), e))?;
        let client = parse_metadata(&metadata)
            .ok_or_else(|| format!("No unix transport or auth token in {}", path.display()))?;
        // As the CLI does, do not send the auth token to a socket placed by another user
        // SAFETY: getuid takes no arguments and does not fail
        let uid = unsafe { libc::getuid() };
        let dirs = socket_dirs_to_trust(&client.endpoint, uid);
        let private = !dirs.is_empty() && dirs.iter().all(|dir| is_private_dir(dir, uid));
        if !private {
            return Err(format!(
                "Orca runtime socket directory is not private: {}",
                client.endpoint.display()
            ));
        }
        Ok(client)
    }

    // Connects once per request (as the CLI does)
    pub fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let mut stream = UnixStream::connect(&self.endpoint)
            .map_err(|e| format!("Cannot connect to Orca runtime: {}", e))?;
        stream
            .set_read_timeout(Some(IO_TIMEOUT))
            .and_then(|_| stream.set_write_timeout(Some(IO_TIMEOUT)))
            .map_err(|e| format!("Cannot set timeout on Orca runtime socket: {}", e))?;
        let id = request_id();
        let mut frame = json!({
            "id": id,
            "authToken": self.auth_token,
            "method": method,
            "params": params,
        })
        .to_string();
        frame.push('\n');
        stream
            .write_all(frame.as_bytes())
            .map_err(|e| format!("{}: cannot send request: {}", method, e))?;
        read_response(BufReader::new(stream), &id, self.runtime_id.as_deref())
            .map_err(|e| format!("{}: {}", method, e))
    }
}

fn metadata_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("ORCA_USER_DATA_PATH").filter(|v| !v.is_empty()) {
        return PathBuf::from(dir).join("orca-runtime.json");
    }
    crate::config::home_dir().join("Library/Application Support/orca/orca-runtime.json")
}

fn parse_metadata(metadata: &Value) -> Option<Client> {
    let endpoint = metadata["transports"]
        .as_array()?
        .iter()
        .find(|transport| transport["kind"].as_str() == Some("unix"))?["endpoint"]
        .as_str()
        .filter(|endpoint| !endpoint.is_empty())?;
    let auth_token = metadata["authToken"]
        .as_str()
        .filter(|token| !token.is_empty())?;
    Some(Client {
        endpoint: PathBuf::from(endpoint),
        auth_token: auth_token.to_string(),
        runtime_id: metadata["runtimeId"].as_str().map(str::to_string),
    })
}

// The directories to check before sending the token, to make sure they are ours alone.
// A socket cannot have a long path, so Orca sometimes moves it to /tmp/.orca-daemon-<uid>/<hash>/.
// Under the shared /tmp, both levels are checked, as the CLI does (if someone else owns the upper
// level, they can swap the lower one)
fn socket_dirs_to_trust(endpoint: &Path, uid: u32) -> Vec<PathBuf> {
    let Some(parent) = endpoint.parent() else {
        return Vec::new();
    };
    let mut dirs = vec![parent.to_path_buf()];
    let relocated_root = PathBuf::from(format!("/tmp/.orca-daemon-{}", uid));
    if endpoint.starts_with(&relocated_root) {
        if let Some(grandparent) = parent.parent() {
            dirs.push(grandparent.to_path_buf());
        }
    }
    dirs
}

// Whether the directory is owned by us and cannot be read or written by other users
fn is_private_dir(dir: &Path, uid: u32) -> bool {
    let Ok(metadata) = std::fs::symlink_metadata(dir) else {
        return false;
    };
    metadata.is_dir() && metadata.uid() == uid && metadata.mode() & 0o077 == 0
}

// Whether Orca's window is shown, from the result of `status.get`.
// `orca open` also waits until this is available (if there is no window, it makes Orca show one)
pub fn desktop_window_is_available(status: &Value) -> bool {
    status["desktopWindowStatus"].as_str() == Some("available")
}

fn request_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!(
        "development-starter-{}-{}-{}",
        std::process::id(),
        nanos,
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

fn read_response(
    reader: impl BufRead,
    id: &str,
    runtime_id: Option<&str>,
) -> Result<Value, String> {
    for line in reader.lines() {
        let line = line.map_err(|e| format!("cannot read response: {}", e))?;
        if line.trim().is_empty() {
            continue;
        }
        let frame: Value =
            serde_json::from_str(&line).map_err(|e| format!("invalid response frame: {}", e))?;
        if frame["_keepalive"].as_bool() == Some(true) {
            continue;
        }
        if frame["id"].as_str() != Some(id) {
            return Err(format!("mismatched response id: {}", frame["id"]));
        }
        // Orca restarted after the metadata was read
        if let (Some(expected), Some(actual)) = (runtime_id, frame["_meta"]["runtimeId"].as_str()) {
            if expected != actual {
                return Err("Orca runtime changed while the request was in flight".to_string());
            }
        }
        if frame["ok"].as_bool() != Some(true) {
            return Err(format!("Orca returned an error: {}", frame["error"]));
        }
        return Ok(frame["result"].clone());
    }
    Err("Orca closed the connection before responding".to_string())
}

// Whether the result of `repo.list` has a repository at this path
pub fn repo_is_registered(repo_list: &Value, project_path: &str) -> bool {
    repo_list["repos"].as_array().is_some_and(|repos| {
        repos
            .iter()
            .any(|repo| repo["path"].as_str() == Some(project_path))
    })
}

pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ds-orca-{}-{}", name, std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parse_metadata_takes_the_unix_transport_and_the_token() {
        // Arrange
        let metadata = json!({
            "runtimeId": "runtime-1",
            "transports": [
                {"kind": "websocket", "endpoint": "ws://0.0.0.0:6768"},
                {"kind": "unix", "endpoint": "/private/orca/o-1.sock"}
            ],
            "authToken": "token-1"
        });
        // Act
        let client = parse_metadata(&metadata);
        // Assert
        assert_eq!(
            client,
            Some(Client {
                endpoint: PathBuf::from("/private/orca/o-1.sock"),
                auth_token: "token-1".to_string(),
                runtime_id: Some("runtime-1".to_string()),
            })
        );
    }

    #[test]
    fn parse_metadata_rejects_metadata_without_a_unix_transport_or_a_token() {
        // Arrange
        let without_unix = json!({
            "transports": [{"kind": "websocket", "endpoint": "ws://0.0.0.0:6768"}],
            "authToken": "token-1"
        });
        let without_token = json!({
            "transports": [{"kind": "unix", "endpoint": "/private/orca/o-1.sock"}],
            "authToken": ""
        });
        // Act
        let results = [
            parse_metadata(&without_unix),
            parse_metadata(&without_token),
        ];
        // Assert
        assert_eq!(results, [None, None]);
    }

    #[test]
    fn read_response_skips_blank_lines_and_keepalives() {
        // Arrange
        let input = "\n{\"_keepalive\":true}\n{\"id\":\"r1\",\"ok\":true,\"result\":{\"n\":1},\"_meta\":{\"runtimeId\":\"rt\"}}\n";
        // Act
        let result = read_response(Cursor::new(input), "r1", Some("rt"));
        // Assert
        assert_eq!(result, Ok(json!({"n": 1})));
    }

    #[test]
    fn read_response_fails_on_a_response_for_another_request() {
        // Arrange
        let input = "{\"id\":\"other\",\"ok\":true,\"result\":{}}\n";
        // Act
        let result = read_response(Cursor::new(input), "r1", None);
        // Assert
        assert!(result.unwrap_err().contains("mismatched response id"));
    }

    #[test]
    fn read_response_fails_when_the_runtime_changed() {
        // Arrange
        let input = "{\"id\":\"r1\",\"ok\":true,\"result\":{},\"_meta\":{\"runtimeId\":\"new\"}}\n";
        // Act
        let result = read_response(Cursor::new(input), "r1", Some("old"));
        // Assert
        assert!(result.unwrap_err().contains("runtime changed"));
    }

    #[test]
    fn read_response_returns_the_error_orca_sent() {
        // Arrange
        let input = "{\"id\":\"r1\",\"ok\":false,\"error\":{\"code\":\"method_not_found\",\"message\":\"Unknown method: x\"}}\n";
        // Act
        let result = read_response(Cursor::new(input), "r1", None);
        // Assert
        assert!(result.unwrap_err().contains("method_not_found"));
    }

    #[test]
    fn read_response_fails_when_the_connection_closes_without_a_response() {
        // Arrange
        let input = "{\"_keepalive\":true}\n";
        // Act
        let result = read_response(Cursor::new(input), "r1", None);
        // Assert
        assert!(result.unwrap_err().contains("closed the connection"));
    }

    #[test]
    fn repo_is_registered_matches_the_whole_path_only() {
        // Arrange
        let repo_list = json!({"repos": [{"path": "/w/foo-bar"}, {"path": "/w/baz"}]});
        // Act
        let results = [
            repo_is_registered(&repo_list, "/w/baz"),
            repo_is_registered(&repo_list, "/w/foo"),
        ];
        // Assert
        assert_eq!(results, [true, false]);
    }

    #[test]
    fn is_private_dir_accepts_only_a_directory_closed_to_others() {
        // Arrange
        let private = temp_dir("private");
        std::fs::set_permissions(&private, std::fs::Permissions::from_mode(0o700)).unwrap();
        let shared = temp_dir("shared");
        std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o755)).unwrap();
        // SAFETY: getuid takes no arguments and does not fail
        let uid = unsafe { libc::getuid() };
        // Act
        let results = [
            is_private_dir(&private, uid),
            is_private_dir(&shared, uid),
            is_private_dir(&private, uid + 1),
        ];
        // Assert
        assert_eq!(results, [true, false, false]);
        std::fs::remove_dir_all(&private).unwrap();
        std::fs::remove_dir_all(&shared).unwrap();
    }

    #[test]
    fn socket_dirs_to_trust_include_the_relocation_root_only_under_tmp() {
        // Arrange
        let relocated = Path::new("/tmp/.orca-daemon-501/abc123/o.sock");
        let in_profile = Path::new("/Users/me/Library/Application Support/orca/o.sock");
        let other_uid = Path::new("/tmp/.orca-daemon-5012/abc123/o.sock");
        // Act
        let results = [
            socket_dirs_to_trust(relocated, 501),
            socket_dirs_to_trust(in_profile, 501),
            socket_dirs_to_trust(other_uid, 501),
        ];
        // Assert
        assert_eq!(
            results,
            [
                vec![
                    PathBuf::from("/tmp/.orca-daemon-501/abc123"),
                    PathBuf::from("/tmp/.orca-daemon-501"),
                ],
                vec![PathBuf::from("/Users/me/Library/Application Support/orca")],
                vec![PathBuf::from("/tmp/.orca-daemon-5012/abc123")],
            ]
        );
    }

    #[test]
    fn desktop_window_is_available_reads_the_top_level_status() {
        // Arrange
        let available = json!({"desktopWindowStatus": "available", "graphStatus": "ready"});
        let closed = json!({"desktopWindowStatus": "unavailable", "graphStatus": "ready"});
        let nested = json!({"app": {"desktopWindowStatus": "available"}});
        // Act
        let results = [
            desktop_window_is_available(&available),
            desktop_window_is_available(&closed),
            desktop_window_is_available(&nested),
        ];
        // Assert
        assert_eq!(results, [true, false, false]);
    }

    #[test]
    fn call_sends_one_json_line_and_returns_the_result() {
        // Arrange
        let dir = temp_dir("call");
        let endpoint = dir.join("o.sock");
        let listener = UnixListener::bind(&endpoint).unwrap();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let request: Value = serde_json::from_str(&line).unwrap();
            let response = json!({
                "id": request["id"],
                "ok": true,
                "result": {"echo": request["params"]},
                "_meta": {"runtimeId": "rt"}
            });
            let mut stream = reader.into_inner();
            writeln!(stream, "{{\"_keepalive\":true}}").unwrap();
            writeln!(stream, "{}", response).unwrap();
            request
        });
        let client = Client {
            endpoint,
            auth_token: "token-1".to_string(),
            runtime_id: Some("rt".to_string()),
        };
        // Act
        let result = client.call("repo.add", json!({"path": "/w/foo"}));
        // Assert
        let request = server.join().unwrap();
        assert_eq!(result, Ok(json!({"echo": {"path": "/w/foo"}})));
        assert_eq!(request["authToken"], "token-1");
        assert_eq!(request["method"], "repo.add");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
