<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { listen } from "@tauri-apps/api/event";
  import { onMount, onDestroy } from "svelte";

  interface ProjectItem {
    name: string;
    path: string;
    has_workspace_file: boolean;
    is_git_repo: boolean;
    modified_time: number;
  }

  interface AppData {
    projects: ProjectItem[];
  }

  const altLabel = navigator.userAgent.includes("Mac") ? "Option" : "Alt";

  let appData = $state<AppData | null>(null);
  // VSCode で現在開いているプロジェクトのルートパス集合。
  // 一覧描画をブロックしないよう、描画後に非同期で取得して色付けに使う。
  let openPaths = $state<Set<string>>(new Set());
  let error = $state<string | null>(null);
  let searchQuery = $state("");
  let selectedIndex = $state(0);
  let filteredProjects = $state<ProjectItem[]>([]);
  let debounceTimer: number | null = null;

  // 記号を除去して正規化する関数
  function normalizeString(str: string): string {
    return str.toLowerCase().replace(/[-_\s.]/g, "");
  }

  // フィルタリング処理を実行する関数
  function performSearch() {
    if (!appData) {
      filteredProjects = [];
      return;
    }
    if (!searchQuery.trim()) {
      filteredProjects = appData.projects;
    } else {
      const normalizedQuery = normalizeString(searchQuery);
      // 前方一致を優先し、次に部分一致
      const exactMatches = appData.projects.filter((p) =>
        normalizeString(p.name).startsWith(normalizedQuery),
      );
      const partialMatches = appData.projects.filter(
        (p) =>
          normalizeString(p.name).includes(normalizedQuery) &&
          !normalizeString(p.name).startsWith(normalizedQuery),
      );
      filteredProjects = [...exactMatches, ...partialMatches];
    }
    if (selectedIndex >= filteredProjects.length) {
      selectedIndex = Math.max(0, filteredProjects.length - 1);
    }
  }

  // 検索入力時のデバウンスハンドラ
  function handleSearchInput() {
    if (debounceTimer !== null) {
      clearTimeout(debounceTimer);
    }
    debounceTimer = setTimeout(() => {
      performSearch();
      debounceTimer = null;
    }, 100);
  }

  // 検索欄をクリアする関数
  function clearSearch() {
    searchQuery = "";
    selectedIndex = 0;
    performSearch();
  }

  // キーボードイベントハンドラ
  async function handleKeydown(event: KeyboardEvent) {
    lastKeydownAt = Date.now();
    cancelFocusRetry();
    // ESC キーは常に処理
    if (event.key === "Escape") {
      event.preventDefault();
      clearSearch();
      await hideApp();
      return;
    }

    // その他のキーはプロジェクトが読み込まれている場合のみ処理
    if (!appData || filteredProjects.length === 0) return;

    const currentProject = filteredProjects[selectedIndex];

    switch (event.key) {
      case "ArrowUp":
        event.preventDefault();
        lastNavigationAt = Date.now();
        focusSearchInput();
        selectedIndex = Math.max(0, selectedIndex - 1);
        scrollToSelected(selectedIndex);
        break;

      case "ArrowDown":
        event.preventDefault();
        lastNavigationAt = Date.now();
        focusSearchInput();
        selectedIndex = Math.min(
          filteredProjects.length - 1,
          selectedIndex + 1,
        );
        scrollToSelected(selectedIndex);
        break;

      case "n":
        if (event.ctrlKey) {
          event.preventDefault();
          lastNavigationAt = Date.now();
          focusSearchInput();
          selectedIndex = Math.min(
            filteredProjects.length - 1,
            selectedIndex + 1,
          );
          scrollToSelected(selectedIndex);
        }
        break;

      case "p":
        if (event.ctrlKey) {
          event.preventDefault();
          lastNavigationAt = Date.now();
          focusSearchInput();
          selectedIndex = Math.max(0, selectedIndex - 1);
          scrollToSelected(selectedIndex);
        }
        break;

      case "Enter":
        // ボタンにフォーカスがある時は、そのボタン自身のクリックに任せる。
        // ここで処理すると、ボタンの動作を潰して選択中プロジェクトを起動してしまう。
        if (event.target instanceof HTMLButtonElement) break;
        event.preventDefault();
        if (event.shiftKey) {
          openVSCode(currentProject);
        } else if (event.altKey) {
          openBeckwell(currentProject);
        } else {
          openDefault(currentProject);
        }
        break;

      default:
        if (event.ctrlKey) {
          handleCtrlShortcut(event, currentProject);
        }
        break;
    }
  }

  // Ctrl + 英字のショートカット。検索欄にフォーカスがあっても効かせるため
  // preventDefault で macOS のテキスト編集キー (Ctrl+A: 行頭 など) を抑止する。
  const ctrlShortcuts: Record<string, (project: ProjectItem) => unknown> = {
    o: (project) => openOrca(project),
    v: (project) => openVSCode(project),
    b: (project) => openBeckwell(project),
    a: (project) => openAstragal(project),
    d: (project) => openDagscape(project),
    c: (project) => openClaudeDesktop(project),
    g: (project) => openCodex(project),
    h: (project) => openGitHub(project),
    r: (project) => openGitHubPRs(project),
  };

  function handleCtrlShortcut(event: KeyboardEvent, project: ProjectItem) {
    const key = event.key.toLowerCase();
    const action = ctrlShortcuts[key];
    if (!action) return;
    event.preventDefault();
    if ((key === "o" || key === "d") && !project.is_git_repo) return;
    action(project);
  }

  // Orca は git リポジトリしか扱えないため、それ以外は VSCode で開く
  function openDefault(project: ProjectItem) {
    if (project.is_git_repo) {
      openOrca(project);
    } else {
      openVSCode(project);
    }
  }

  // アクション実行中のプロジェクトのパス。該当行を暗くしてスピナーを出す。
  // null でない間は他のアクションを受け付けない (二度押し防止)。
  let runningActionPath = $state<string | null>(null);
  let actionSequence = 0;
  const ACTION_FEEDBACK_TIMEOUT_MS = 10000;

  // アクションの失敗理由。画面下部のスナックバーに一定時間だけ表示する。
  let snackbarMessage = $state<string | null>(null);
  let snackbarTimer: ReturnType<typeof setTimeout> | null = null;
  const SNACKBAR_DURATION_MS = 8000;

  function hideSnackbar() {
    if (snackbarTimer !== null) {
      clearTimeout(snackbarTimer);
      snackbarTimer = null;
    }
    snackbarMessage = null;
  }

  // ユーザーが閉じた時と時間切れの時。失敗を見せるために残していたウインドウを片付ける
  function dismissSnackbar() {
    hideSnackbar();
    hideIfUnfocusedAndIdle();
  }

  function showSnackbar(message: string) {
    hideSnackbar();
    snackbarMessage = message;
    snackbarTimer = setTimeout(dismissSnackbar, SNACKBAR_DURATION_MS);
  }

  // プロジェクトに対するアクションを 1 つ実行し、成功したらウインドウを隠す。
  // 検索の解除は隠した後に行う。先に解除すると一覧が全件に戻り、
  // スピナーを出している行が画面外に流れてしまう。
  async function runAction(
    project: ProjectItem,
    action: () => Promise<unknown>,
  ) {
    if (runningActionPath !== null) return;
    const sequence = ++actionSequence;
    runningActionPath = project.path;
    hideSnackbar();
    // タイムアウト後に別のアクションが始まっていたら、遅れて完了した古いアクションは
    // 画面に何もしない (新しいアクションの表示・検索・ウインドウを巻き込まないため)
    const isLatest = () => actionSequence === sequence;
    const endFeedback = () => {
      if (isLatest()) {
        runningActionPath = null;
        hideIfUnfocusedAndIdle();
      }
    };
    // 外部プロセスが応答しないと invoke が返らず、行が操作不能のまま残るため時間で解除する
    const timer = setTimeout(endFeedback, ACTION_FEEDBACK_TIMEOUT_MS);
    try {
      await action();
      if (isLatest()) {
        await hideApp();
        clearSearch();
      }
    } catch (e) {
      console.error("Failed to run action:", e);
      if (isLatest()) {
        showSnackbar(String(e));
      }
    } finally {
      clearTimeout(timer);
      endFeedback();
    }
  }

  const invokeAction = (command: string) => (project: ProjectItem) =>
    runAction(project, () => invoke(command, { projectPath: project.path }));

  const openVSCode = (project: ProjectItem) =>
    runAction(project, () =>
      invoke("open_vscode", {
        projectPath: project.path,
        hasWorkspaceFile: project.has_workspace_file,
      }),
    );
  const openOrca = invokeAction("open_orca");
  const openAstragal = invokeAction("open_astragal");
  const openDagscape = invokeAction("open_dagscape");
  const openBeckwell = invokeAction("open_beckwell");
  const openClaudeDesktop = invokeAction("open_claude_desktop");
  const openCodex = invokeAction("open_codex");
  const openGitHub = invokeAction("open_github");
  const openGitHubPRs = invokeAction("open_github_prs");
  const copyProjectPath = (project: ProjectItem) =>
    runAction(project, () => navigator.clipboard.writeText(project.path));

  // VSCode で開いているプロジェクトのパスを非同期で取得する。
  // 一覧描画を待たせないため await せずに呼び出し、結果が返ったら色付けする。
  async function loadOpenPaths() {
    try {
      const paths = await invoke<string[]>("get_open_vscode_project_paths");
      openPaths = new Set(paths);
    } catch (e) {
      console.error("Failed to load open project paths:", e);
    }
  }

  async function reloadProjects() {
    try {
      appData = await invoke<AppData>("get_projects");
      performSearch();
      // 起動中プロジェクトの色付けは描画をブロックしないよう非同期で更新
      loadOpenPaths();
      console.log("Projects reloaded");
      // 再読み込み後にフォーカスを戻す
      setTimeout(() => {
        if (searchInputRef) {
          searchInputRef.focus();
        }
      }, 100);
    } catch (e) {
      error = String(e);
    }
  }

  async function hideApp() {
    // 隠れている間はタイマーが間引かれ、再表示した時に古いエラーが残って見えるため先に消す
    hideSnackbar();
    try {
      await invoke("hide_window", { onlyIfUnfocused: false });
    } catch (error) {
      console.error("Failed to hide app:", error);
    }
  }

  // フォーカスを失ったら隠す。ウインドウはすべての Space で他のアプリより手前に出るので、
  // 出したままだと使っていない間も他のアプリの上に残る。
  // アクションの実行中と失敗の表示中は、結果を見せるために隠さない。それらが終わった時にもう一度呼ぶ
  async function hideIfUnfocusedAndIdle() {
    if (runningActionPath !== null || snackbarMessage !== null) return;
    try {
      await invoke("hide_window", { onlyIfUnfocused: true });
    } catch (error) {
      console.error("Failed to hide app:", error);
    }
  }

  // ホットキーやトレイなど、この画面の外から隠された時も次の表示に前の状態を残さない。
  // 実行中のアクションは画面から切り離す。そのままにすると、出し直した後に完了した時、
  // 出し直したウインドウを隠したり、前の表示での失敗を出したりする
  function resetAfterHidden() {
    actionSequence++;
    runningActionPath = null;
    hideSnackbar();
    hideTooltip();
    clearSearch();
  }

  let searchInputRef = $state<HTMLInputElement>();
  let listContainerRef = $state<HTMLDivElement>();
  // ウインドウフォーカス監視の解除関数
  let unlistenFocus: (() => void) | null = null;
  let unlistenHidden: (() => void) | null = null;
  let lastNavigationAt = 0;
  let autoFocusTimer: ReturnType<typeof setInterval> | null = null;
  const AUTO_FOCUS_INTERVAL_MS = 5000;
  const AUTO_FOCUS_IDLE_MS = 20000;

  let focusRetryTimers: ReturnType<typeof setTimeout>[] = [];
  let lastKeydownAt = 0;
  let composing = false;
  const FOCUS_RETRY_SUPPRESS_MS = 1000;

  function focusSearchInput() {
    if (searchInputRef && document.activeElement !== searchInputRef) {
      searchInputRef.focus();
    }
  }

  function cancelFocusRetry() {
    focusRetryTimers.forEach(clearTimeout);
    focusRetryTimers = [];
  }

  // Mission Control で別スペースから戻った直後などは、ウインドウのフォーカス取得と
  // WebView のキー入力受付が揃わず focus() が効かないことがあるため、時間差で複数回試す。
  // DOM 上は検索欄が activeElement のまま入力を受け付けない状態もあり得るので、blur してから当て直す。
  // blur は IME の未確定文字を確定・破棄させるため、ユーザーが操作を始めていたら当て直さない。
  // Tauri と DOM のフォーカス通知は到着順が不定で、キー操作の後に遅れて届くこともある
  function focusSearchInputWithRetry() {
    cancelFocusRetry();
    const scheduledAt = Date.now();
    if (scheduledAt - lastKeydownAt < FOCUS_RETRY_SUPPRESS_MS) return;
    focusRetryTimers = [0, 100, 300, 800].map((delay) =>
      setTimeout(() => {
        if (composing || lastKeydownAt >= scheduledAt) return;
        searchInputRef?.blur();
        searchInputRef?.focus();
      }, delay),
    );
  }

  // 再アクティブ時の取りこぼし対策の保険。入力中・選択操作中は邪魔しない。
  // Tab で一覧内へ移したフォーカスを戻すと、次の Tab の起点がずれて意図しない行を開くため一覧内は除外する
  function autoFocusIfIdle() {
    if (searchQuery !== "") return;
    if (Date.now() - lastNavigationAt < AUTO_FOCUS_IDLE_MS) return;
    if (listContainerRef?.contains(document.activeElement)) return;
    focusSearchInput();
  }

  // 選択項目がスクロールエリア中央付近に来るようにスクロール
  function scrollToSelected(index: number) {
    requestAnimationFrame(() => {
      const container = listContainerRef;
      if (!container) return;
      const row = container.querySelector(
        `[data-index="${index}"]`,
      ) as HTMLElement | null;
      if (!row) return;
      const rowCenter = row.offsetTop + row.offsetHeight / 2;
      const targetScroll = rowCenter - container.clientHeight / 2 - row.offsetHeight;
      container.scrollTop = Math.max(0, targetScroll);
    });
  }

  onMount(async () => {
    window.addEventListener("focus", focusSearchInputWithRetry);
    autoFocusTimer = setInterval(autoFocusIfIdle, AUTO_FOCUS_INTERVAL_MS);
    try {
      // このアプリは閉じても hide されるだけで onMount は再実行されないため、
      // ウインドウが再表示/フォーカスされるたびに起動中状態を取り直す
      unlistenFocus = await getCurrentWindow().onFocusChanged(
        ({ payload: focused }) => {
          if (focused) {
            loadOpenPaths();
            focusSearchInputWithRetry();
          } else {
            hideIfUnfocusedAndIdle();
          }
        },
      );
      unlistenHidden = await listen("main-window-hidden", resetAfterHidden);
    } catch (e) {
      console.error("Failed to listen window events:", e);
    }
    try {
      appData = await invoke<AppData>("get_projects");
      // 初期検索を実行（全プロジェクト表示）
      performSearch();
      // 起動中プロジェクトの色付けは描画をブロックしないよう非同期で更新
      loadOpenPaths();
      // データ読み込み完了後にフォーカス
      setTimeout(() => {
        if (searchInputRef) {
          searchInputRef.focus();
        }
      }, 100);
    } catch (e) {
      error = String(e);
    }
  });

  onDestroy(() => {
    unlistenFocus?.();
    unlistenHidden?.();
    window.removeEventListener("focus", focusSearchInputWithRetry);
    if (autoFocusTimer !== null) clearInterval(autoFocusTimer);
    cancelFocusRetry();
  });

  // ネイティブの title ツールチップは表示まで待たされるので、data-tooltip を持つ要素に自前で即表示する。
  // リストのスクロール領域に切り取られないよう、position: fixed でページ直下に 1 つだけ置く。
  let tooltip = $state<{ text: string; anchorX: number; anchorY: number } | null>(null);
  let tooltipRef = $state<HTMLDivElement>();
  let tooltipLeft = $state(0);
  const TOOLTIP_MARGIN = 4;

  function handleTooltipMouseover(event: MouseEvent) {
    const target = (event.target as Element | null)?.closest<HTMLElement>("[data-tooltip]");
    const text = target?.dataset.tooltip;
    if (!target || !text) {
      tooltip = null;
      return;
    }
    const rect = target.getBoundingClientRect();
    tooltip = { text, anchorX: rect.left + rect.width / 2, anchorY: rect.top };
  }

  function hideTooltip() {
    tooltip = null;
  }

  // 右端のボタンでは吹き出しがウインドウからはみ出すので、本体だけ内側へずらし、ツノはボタンを指したままにする
  $effect(() => {
    if (!tooltip || !tooltipRef) return;
    const width = tooltipRef.offsetWidth;
    const maxLeft = window.innerWidth - width - TOOLTIP_MARGIN;
    tooltipLeft = Math.max(TOOLTIP_MARGIN, Math.min(tooltip.anchorX - width / 2, maxLeft));
  });
</script>

<svelte:window
  onkeydown={(e) => {
    // 検索で一覧が描き変わると、吹き出しが指していたボタンが消えたまま残るので、キー入力で閉じる
    hideTooltip();
    handleKeydown(e);
  }}
  onblur={hideTooltip}
/>
<svelte:document
  onmouseover={handleTooltipMouseover}
  onmouseout={(e) => {
    if (!e.relatedTarget) hideTooltip();
  }}
  onscrollcapture={hideTooltip}
  onmousedown={hideTooltip}
/>

{#if tooltip}
  <div
    bind:this={tooltipRef}
    data-annotate="tooltip"
    role="tooltip"
    class="tooltip"
    style:left="{tooltipLeft}px"
    style:top="{tooltip.anchorY}px"
  >
    {tooltip.text}
    <span class="tooltip-arrow" style:left="{tooltip.anchorX - tooltipLeft}px"></span>
  </div>
{/if}

<main
  class="h-screen w-full overflow-hidden bg-gray-900 text-white flex flex-col"
>
  <div class="flex flex-col h-full">
    <!-- 検索ボックス（固定）。タイトルバーが無いので、入力欄の周りをつかんでウインドウを動かす -->
    <div
      data-tauri-drag-region
      class="flex-shrink-0 p-4 border-b border-gray-700 bg-gray-900"
    >
      <input
        bind:this={searchInputRef}
        bind:value={searchQuery}
        placeholder="Search projects..."
        class="w-full bg-gray-800 text-white px-4 py-2 rounded-lg border border-gray-600 focus:border-blue-500 focus:outline-none"
        oninput={handleSearchInput}
        oncompositionstart={() => {
          composing = true;
        }}
        oncompositionend={() => {
          composing = false;
        }}
        onkeydown={(e) => {
          if ((e.key === "Backspace" || e.key === "Delete") && searchQuery === "") {
            e.preventDefault();
            reloadProjects();
          }
        }}
      />
    </div>

    <!-- プロジェクトリスト（スクロール可能） -->
    <div
      bind:this={listContainerRef}
      class="flex-1 overflow-y-auto overflow-x-hidden min-h-0 scrollbar-custom"
    >
      {#if error}
        <div class="flex items-center justify-center h-full">
          <div class="text-red-400 text-center">
            <div class="text-lg font-medium">Error</div>
            <div class="text-sm mt-2">{error}</div>
          </div>
        </div>
      {:else if appData && appData.projects.length > 0}
        {#if filteredProjects.length > 0}
          {#each filteredProjects as project, index}
            <div
              data-index={index}
              class="project-row px-4 py-3 border-b border-gray-700 hover:bg-gray-800 cursor-pointer flex items-center justify-between relative"
              class:bg-blue-600={selectedIndex === index}
              class:hover:bg-blue-700={selectedIndex === index}
              aria-busy={runningActionPath === project.path}
              onclick={() => {
                selectedIndex = index;
                openDefault(project);
              }}
              onfocusin={() => {
                // 自動フォーカスで検索欄へ戻されても、Enter が Tab で選んだ行 (行内ボタンを含む) を開くようにする
                selectedIndex = index;
              }}
              onkeydown={(e) => {
                // 起動はウインドウの keydown に任せる (ここでも起動すると二重に開く)。
                // 修飾キー付き Enter もウインドウ側で振り分けるため、選択だけ合わせる。
                if (e.key === "Enter") {
                  selectedIndex = index;
                }
              }}
              role="button"
              tabindex="0"
            >
              <div>
                <div class="font-medium flex items-center gap-2 min-w-0">
                  <span
                    class="truncate"
                    class:text-yellow-200={openPaths.has(project.path)}
                    >{project.name}</span
                  >
                  {#if openPaths.has(project.path)}
                    <span
                      class="flex-shrink-0 text-[10px] leading-none uppercase tracking-wide text-yellow-200 border border-yellow-200/60 rounded px-1.5 py-0.5"
                      >Editing</span
                    >
                  {/if}
                </div>
                <div class="text-xs text-gray-400 truncate">{project.path}</div>
              </div>
              {#if project.has_workspace_file}
                <div class="absolute top-3 right-3">
                  <div class="text-xs bg-green-600 px-2 py-1 rounded">
                    .code-workspace
                  </div>
                </div>
              {/if}
              <div
                class={`hover-menu absolute right-2 z-10 flex flex-row gap-3 text-xl ${
                  // 先頭行は上にはみ出すとリストのスクロール領域に切り取られるので、行の内側に収める
                  index === 0 ? "top-1" : "-top-2"
                }`}
              >
                <button
                  data-annotate="button-orca"
                  data-tooltip={project.is_git_repo
                    ? "Open in Orca"
                    : "Open in Orca (not a git repository)"}
                  aria-label="Open in Orca"
                  aria-disabled={!project.is_git_repo}
                  onclick={(e) => {
                    e.stopPropagation();
                    // git リポジトリでない場合は無効。ここでクリックを握り潰すことで、
                    // 親 (.project-row) の onclick (デフォルトアクション) への伝播も確実に防ぐ。
                    if (!project.is_git_repo) return;
                    openOrca(project);
                  }}
                  class={`function-button ${
                    project.is_git_repo
                      ? "hover:bg-cyan-400!"
                      : "opacity-30 cursor-not-allowed"
                  }`}
                >
                  <!-- Orca (com.stablyai.orca) 公式ロゴ。アプリバンドル同梱の logo.svg 由来。
                       ボタンの文字色に追従させるため fill を currentColor にしている。
                       ロゴは横長 (約 1.57:1) なので、レターボックスを避けるため縦横比に
                       合わせたサイズを指定している。 -->
                  <svg
                    viewBox="0 0 318.60232 202.66667"
                    fill="currentColor"
                    aria-hidden="true"
                    style="width: 1.5em; height: 0.95em;"
                  >
                    <g transform="translate(-6.6666669,-70.666669)">
                      <path
                        d="m 177.81311,248.33334 c 23.82304,-41.29793 40.54045,-66.84626 49.51207,-75.66667 6.81685,-6.70196 10.07373,-8.7374 20.07265,-12.54475 34.57822,-13.16655 61.04674,-26.78733 72.37222,-37.24295 9.62924,-8.88966 9.34286,-9.01142 -23.43671,-9.964 -35.71756,-1.03796 -43.72989,0.42119 -62.17546,11.323 -16.72118,9.88265 -34.20103,30.11225 -42.74704,49.47157 -2.57353,5.82985 -14.81294,44.3056 -27.96399,87.90747 -2.86036,9.48343 -3.02466,11.71633 -0.86213,11.71633 0.44382,0 7.29659,-11.25 15.22839,-25 z m -65.14644,-8.32267 C 120,239.3326 130.5,237.50979 136,235.95998 c 5.5,-1.5498 12.25,-3.13783 15,-3.52895 2.75,-0.39111 5,-0.95485 5,-1.25275 0,-0.29789 2.15135,-7.58487 4.78078,-16.19328 8.49209,-27.80201 12.21334,-40.41629 21.13747,-71.65166 4.81891,-16.86667 11.23502,-39.185 14.25802,-49.596301 5.12803,-17.66103 5.74763,-23.07037 2.64253,-23.07037 -1.84887,0 -4.07048,6.908293 -16.72243,52.000001 -21.78975,77.65896 -20.80806,74.74393 -26.84794,79.72251 -7.5925,6.25838 -25.03916,14.82524 -36.10856,17.73044 -17.0947,4.48656 -33.410599,3.86724 -53.116765,-2.01622 -18.569242,-5.54403 -23.142662,-5.80284 -33.639754,-1.9037 -5.875424,2.18242 -9.864152,5.04363 -16.716684,11.99127 -4.95,5.0187 -9.0000001,10.02884 -9.0000001,11.13364 0,1.75174 5.9276921,2.00299 46.3333351,1.96383 25.483334,-0.0247 52.333338,-0.59969 59.666668,-1.27777 z M 252.69513,104.63708 c 12.18267,-3.48651 15.77304,-7.895503 9.63821,-11.835773 -10.19296,-6.546726 -36.19849,-1.77301 -41.19436,7.561863 -1.2556,2.3461 -0.98698,3.2037 1.68353,5.375 2.69471,2.19098 4.59991,2.47691 12.53928,1.88189 5.14899,-0.3859 12.94899,-1.72824 17.33334,-2.98298 z"
                      />
                    </g>
                  </svg>
                </button>
                <button
                  data-annotate="button-vscode"
                  data-tooltip="Open in VSCode"
                  aria-label="Open in VSCode"
                  onclick={(e) => {
                    e.stopPropagation();
                    openVSCode(project);
                  }}
                  class="function-button hover:bg-blue-400!"
                >
                  <i class="bi bi-file-code-fill"></i>
                </button>
                <button
                  data-annotate="button-beckwell"
                  data-tooltip="Open in Beckwell"
                  aria-label="Open in Beckwell"
                  onclick={(e) => {
                    e.stopPropagation();
                    openBeckwell(project);
                  }}
                  class="function-button hover:bg-indigo-400!"
                >
                  <i class="bi bi-chat-square-text-fill" style="font-size: 0.9em;"></i>
                </button>
                <button
                  data-annotate="button-claude"
                  data-tooltip="Open in Claude Desktop"
                  aria-label="Open in Claude Desktop"
                  onclick={(e) => {
                    e.stopPropagation();
                    openClaudeDesktop(project);
                  }}
                  class="function-button hover:bg-orange-300!"
                >
                  <!-- Claude ロゴ (Simple Icons, CC0) -->
                  <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" style="width: 0.9em; height: 0.9em;">
                    <path d="m4.7144 15.9555 4.7174-2.6471.079-.2307-.079-.1275h-.2307l-.7893-.0486-2.6956-.0729-2.3375-.0971-2.2646-.1214-.5707-.1215-.5343-.7042.0546-.3522.4797-.3218.686.0608 1.5179.1032 2.2767.1578 1.6514.0972 2.4468.255h.3886l.0546-.1579-.1336-.0971-.1032-.0972L6.973 9.8356l-2.55-1.6879-1.3356-.9714-.7225-.4918-.3643-.4614-.1578-1.0078.6557-.7225.8803.0607.2246.0607.8925.686 1.9064 1.4754 2.4893 1.8336.3643.3035.1457-.1032.0182-.0728-.164-.2733-1.3539-2.4467-1.445-2.4893-.6435-1.032-.17-.6194c-.0607-.255-.1032-.4674-.1032-.7285L6.287.1335 6.6997 0l.9957.1336.419.3642.6192 1.4147 1.0018 2.2282 1.5543 3.0296.4553.8985.2429.8318.091.255h.1579v-.1457l.1275-1.706.2368-2.0947.2307-2.6957.0789-.7589.3764-.9107.7468-.4918.5828.2793.4797.686-.0668.4433-.2853 1.8517-.5586 2.9021-.3643 1.9429h.2125l.2429-.2429.9835-1.3053 1.6514-2.0643.7286-.8196.85-.9046.5464-.4311h1.0321l.759 1.1293-.34 1.1657-1.0625 1.3478-.8804 1.1414-1.2628 1.7-.7893 1.36.0729.1093.1882-.0183 2.8535-.607 1.5421-.2794 1.8396-.3157.8318.3886.091.3946-.3278.8075-1.967.4857-2.3072.4614-3.4364.8136-.0425.0304.0486.0607 1.5482.1457.6618.0364h1.621l3.0175.2247.7892.522.4736.6376-.079.4857-1.2142.6193-1.6393-.3886-3.825-.9107-1.3113-.3279h-.1822v.1093l1.0929 1.0686 2.0035 1.8092 2.5075 2.3314.1275.5768-.3218.4554-.34-.0486-2.2039-1.6575-.85-.7468-1.9246-1.621h-.1275v.17l.4432.6496 2.3436 3.5214.1214 1.0807-.17.3521-.6071.2125-.6679-.1214-1.3721-1.9246L14.38 17.959l-1.1414-1.9428-.1397.079-.674 7.2552-.3156.3703-.7286.2793-.6071-.4614-.3218-.7468.3218-1.4753.3886-1.9246.3157-1.53.2853-1.9004.17-.6314-.0121-.0425-.1397.0182-1.4328 1.9672-2.1796 2.9446-1.7243 1.8456-.4128.164-.7164-.3704.0667-.6618.4008-.5889 2.386-3.0357 1.4389-1.882.929-1.0868-.0062-.1579h-.0546l-6.3385 4.1164-1.1293.1457-.4857-.4554.0608-.7467.2307-.2429 1.9064-1.3114Z" />
                  </svg>
                </button>
                <button
                  data-annotate="button-codex"
                  data-tooltip="Open in ChatGPT (Codex)"
                  aria-label="Open in ChatGPT (Codex)"
                  onclick={(e) => {
                    e.stopPropagation();
                    openCodex(project);
                  }}
                  class="function-button hover:bg-emerald-400!"
                >
                  <!-- OpenAI ロゴ (Simple Icons, CC0) -->
                  <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" style="width: 0.9em; height: 0.9em;">
                    <path d="M22.2819 9.8211a5.9847 5.9847 0 0 0-.5157-4.9108 6.0462 6.0462 0 0 0-6.5098-2.9A6.0651 6.0651 0 0 0 4.9807 4.1818a5.9847 5.9847 0 0 0-3.9977 2.9 6.0462 6.0462 0 0 0 .7427 7.0966 5.98 5.98 0 0 0 .511 4.9107 6.051 6.051 0 0 0 6.5146 2.9001A5.9847 5.9847 0 0 0 13.2599 24a6.0557 6.0557 0 0 0 5.7718-4.2058 5.9894 5.9894 0 0 0 3.9977-2.9001 6.0557 6.0557 0 0 0-.7475-7.0729zm-9.022 12.6081a4.4755 4.4755 0 0 1-2.8764-1.0408l.1419-.0804 4.7783-2.7582a.7948.7948 0 0 0 .3927-.6813v-6.7369l2.02 1.1686a.071.071 0 0 1 .038.052v5.5826a4.504 4.504 0 0 1-4.4945 4.4944zm-9.6607-4.1254a4.4708 4.4708 0 0 1-.5346-3.0137l.142.0852 4.783 2.7582a.7712.7712 0 0 0 .7806 0l5.8428-3.3685v2.3324a.0804.0804 0 0 1-.0332.0615L9.74 19.9502a4.4992 4.4992 0 0 1-6.1408-1.6464zM2.3408 7.8956a4.485 4.485 0 0 1 2.3655-1.9728V11.6a.7664.7664 0 0 0 .3879.6765l5.8144 3.3543-2.0201 1.1685a.0757.0757 0 0 1-.071 0l-4.8303-2.7865A4.504 4.504 0 0 1 2.3408 7.872zm16.5963 3.8558L13.1038 8.364 15.1192 7.2a.0757.0757 0 0 1 .071 0l4.8303 2.7913a4.4944 4.4944 0 0 1-.6765 8.1042v-5.6772a.79.79 0 0 0-.407-.667zm2.0107-3.0231l-.142-.0852-4.7735-2.7818a.7759.7759 0 0 0-.7854 0L9.409 9.2297V6.8974a.0662.0662 0 0 1 .0284-.0615l4.8303-2.7866a4.4992 4.4992 0 0 1 6.6802 4.66zM8.3065 12.863l-2.02-1.1638a.0804.0804 0 0 1-.038-.0567V6.0742a4.4992 4.4992 0 0 1 7.3757-3.4537l-.142.0805L8.704 5.459a.7948.7948 0 0 0-.3927.6813zm1.0976-2.3654l2.602-1.4998 2.6069 1.4998v2.9994l-2.5974 1.4997-2.6067-1.4997Z" />
                  </svg>
                </button>
                <button
                  data-annotate="button-astragal"
                  data-tooltip="Open in Astragal"
                  aria-label="Open in Astragal"
                  onclick={(e) => {
                    e.stopPropagation();
                    openAstragal(project);
                  }}
                  class="function-button hover:bg-green-400!"
                >
                  <i class="bi bi-terminal-fill"></i>
                </button>
                <button
                  data-annotate="button-dagscape"
                  data-tooltip={project.is_git_repo
                    ? "Open in Dagscape"
                    : "Open in Dagscape (not a git repository)"}
                  aria-label="Open in Dagscape"
                  aria-disabled={!project.is_git_repo}
                  onclick={(e) => {
                    e.stopPropagation();
                    if (!project.is_git_repo) return;
                    openDagscape(project);
                  }}
                  class={`function-button ${
                    project.is_git_repo
                      ? "hover:bg-amber-400!"
                      : "opacity-30 cursor-not-allowed"
                  }`}
                >
                  <i class="bi bi-sign-merge-right"></i>
                </button>
                <button
                  data-annotate="button-github"
                  data-tooltip="Open GitHub page"
                  aria-label="Open GitHub page"
                  onclick={(e) => {
                    e.stopPropagation();
                    openGitHub(project);
                  }}
                  class="function-button hover:bg-purple-400!"
                >
                  <i class="bi bi-github"></i>
                </button>
                <button
                  data-annotate="button-github-prs"
                  data-tooltip="Open GitHub Pull Requests"
                  aria-label="Open GitHub Pull Requests"
                  onclick={(e) => {
                    e.stopPropagation();
                    openGitHubPRs(project);
                  }}
                  class="function-button hover:bg-orange-400!"
                >
                  <i class="bi bi-git"></i>
                </button>
                <button
                  data-annotate="button-copy-path"
                  data-tooltip="Copy project path"
                  aria-label="Copy project path"
                  onclick={(e) => {
                    e.stopPropagation();
                    copyProjectPath(project);
                  }}
                  class="function-button hover:bg-yellow-400!"
                >
                  <i class="bi bi-clipboard-fill" style="font-size: 0.9em;"></i>
                </button>
              </div>
              {#if runningActionPath === project.path}
                <div
                  class="absolute inset-0 z-30 flex items-center justify-center bg-black/40 cursor-progress"
                  role="status"
                  aria-label="Running"
                >
                  <div
                    class="h-6 w-6 rounded-full border-2 border-white/30 border-t-white animate-spin"
                  ></div>
                </div>
              {/if}
            </div>
          {/each}
        {:else}
          <div class="flex items-center justify-center h-full p-6">
            <div class="text-gray-400">No projects match your search</div>
          </div>
        {/if}
      {:else}
        <div class="flex items-center justify-center h-full">
          <div class="text-gray-400 text-center">
            <div class="text-lg font-medium">No projects found</div>
            <div class="text-sm mt-2">
              Make sure ~/workspace directory exists and contains projects
            </div>
          </div>
        </div>
      {/if}
    </div>

    <!-- ヘルプ（固定） -->
    <div
      class="relative flex-shrink-0 p-3 bg-gray-800 border-t border-gray-700 text-sm text-gray-300"
    >
      {#if snackbarMessage}
        <div
          class="absolute bottom-full inset-x-0 z-40 flex justify-center p-3 pointer-events-none"
        >
          <div
            data-annotate="snackbar-error"
            role="alert"
            class="pointer-events-auto flex items-start gap-3 max-w-full rounded-lg bg-red-600 px-4 py-2 text-white shadow-lg"
          >
            <div class="min-w-0 max-h-32 overflow-y-auto break-words whitespace-pre-wrap">
              {snackbarMessage}
            </div>
            <button
              data-annotate="button-snackbar-close"
              aria-label="Close"
              class="flex-shrink-0 cursor-pointer"
              onclick={dismissSnackbar}
            >
              <i class="bi bi-x-lg"></i>
            </button>
          </div>
        </div>
      {/if}
      <div class="text-xs">
        <span class="tip">↑↓: Navigate</span>
        <span class="tip">Enter: Orca</span>
        <span class="tip">Shift+Enter: VSCode</span>
        <span class="tip">{altLabel}+Enter: Beckwell</span>
        <span class="tip">Ctrl+O: Orca</span>
        <span class="tip">Ctrl+V: VSCode</span>
        <span class="tip">Ctrl+B: Beckwell</span>
        <span class="tip">Ctrl+A: Astragal</span>
        <span class="tip">Ctrl+D: Dagscape</span>
        <span class="tip">Ctrl+C: Claude</span>
        <span class="tip">Ctrl+G: ChatGPT</span>
        <span class="tip">Ctrl+H: GitHub</span>
        <span class="tip">Ctrl+R: Pull Requests</span>
        <span class="tip">Esc: Hide</span>
      </div>
    </div>
  </div>
</main>

<style>
  @reference "tailwindcss";
  .function-button {
    @apply w-8 h-8 cursor-pointer rounded-full flex justify-center items-center bg-gray-100 text-gray-800 transition-colors z-20;
  }
  .project-row {
    .hover-menu {
      display: none;
    }
    &:hover {
      .hover-menu {
        display: flex;
      }
    }
  }
  .tooltip {
    @apply fixed z-50 pointer-events-none whitespace-nowrap rounded bg-gray-950 px-2 py-1 text-xs text-white shadow-lg;
    transform: translateY(calc(-100% - 8px));
  }
  .tooltip-arrow {
    @apply absolute top-full -translate-x-1/2 border-6 border-transparent border-t-gray-950;
  }
  .tip {
    @apply bg-gray-700 px-1 py-0.5 rounded inline-block mr-1 mb-1;
  }

  /* スクロールバーのスタイル */
  :global(.scrollbar-custom::-webkit-scrollbar) {
    width: 6px;
  }
  :global(.scrollbar-custom::-webkit-scrollbar-track) {
    background: #1f2937;
  }
  :global(.scrollbar-custom::-webkit-scrollbar-thumb) {
    background: #4b5563;
    border-radius: 3px;
  }
  :global(.scrollbar-custom::-webkit-scrollbar-thumb:hover) {
    background: #6b7280;
  }
</style>
