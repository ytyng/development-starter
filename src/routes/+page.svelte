<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { hide } from "@tauri-apps/api/app";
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
        selectedIndex = Math.max(0, selectedIndex - 1);
        scrollToSelected(selectedIndex);
        break;

      case "ArrowDown":
        event.preventDefault();
        selectedIndex = Math.min(
          filteredProjects.length - 1,
          selectedIndex + 1,
        );
        scrollToSelected(selectedIndex);
        break;

      case "n":
        if (event.ctrlKey) {
          event.preventDefault();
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
          selectedIndex = Math.max(0, selectedIndex - 1);
          scrollToSelected(selectedIndex);
        }
        break;

      case "r":
        if (event.ctrlKey) {
          // Control + R: GitHub Pull Requests を開く
          if (event.target === searchInputRef) return; // 検索フォーカス中は無視
          event.preventDefault();
          openGitHubPRs(currentProject);
        }
        break;

      case "Enter":
        event.preventDefault();
        clearSearch();
        if (event.shiftKey && event.altKey) {
          // Option + Shift + Enter: 両方起動
          openBothApps(currentProject);
        } else if (event.shiftKey) {
          // Shift + Enter: iTerm起動
          openITerm(currentProject);
        } else if (event.altKey) {
          // Option + Enter: 両方起動
          openBothApps(currentProject);
        } else {
          // Enter: VSCode起動
          openVSCode(currentProject);
        }
        break;

      case "g":
        if (event.ctrlKey) {
          // Control + G: GitHub ページを開く
          if (event.target === searchInputRef) return; // 検索フォーカス中は無視
          event.preventDefault();
          openGitHub(currentProject);
        }
        break;
    }
  }

  // アプリケーション起動関数
  async function openVSCode(project: ProjectItem, shouldHide: boolean = true) {
    try {
      console.log("openVSCode called, shouldHide:", shouldHide); // デバッグ用
      await invoke("open_vscode", {
        projectPath: project.path,
        hasWorkspaceFile: project.has_workspace_file,
      });
      // プロジェクトを開いた後、指定された場合はアプリを非表示
      if (shouldHide) {
        console.log("Calling hideApp from openVSCode"); // デバッグ用
        await hideApp();
      }
    } catch (e) {
      console.error("Failed to open VSCode:", e);
    }
  }

  async function openITerm(project: ProjectItem, shouldHide: boolean = true) {
    try {
      await invoke("open_iterm", { projectPath: project.path });
      // プロジェクトを開いた後、指定された場合はアプリを非表示
      if (shouldHide) {
        await hideApp();
      }
    } catch (e) {
      console.error("Failed to open iTerm:", e);
    }
  }

  async function openOrca(project: ProjectItem, shouldHide: boolean = true) {
    try {
      await invoke("open_orca", { projectPath: project.path });
      // プロジェクトを開いた後、指定された場合はアプリを非表示
      if (shouldHide) {
        await hideApp();
      }
    } catch (e) {
      console.error("Failed to open Orca:", e);
    }
  }

  // 両方のアプリを起動してから非表示にする関数
  async function openBothApps(project: ProjectItem) {
    try {
      // 両方を並列起動してから非表示
      await Promise.all([
        openVSCode(project, false),
        openITerm(project, false),
      ]);
      await hideApp();
    } catch (e) {
      console.error("Failed to open applications:", e);
    }
  }

  async function openGitHub(project: ProjectItem) {
    try {
      await invoke("open_github", { projectPath: project.path });
    } catch (e) {
      console.error("Failed to open GitHub:", e);
    }
  }

  async function openGitHubPRs(project: ProjectItem) {
    try {
      await invoke("open_github_prs", { projectPath: project.path });
    } catch (e) {
      console.error("Failed to open GitHub PRs:", e);
    }
  }

  async function copyProjectPath(project: ProjectItem) {
    try {
      await navigator.clipboard.writeText(project.path);
      console.log("Project path copied to clipboard:", project.path);
      await hideApp();
    } catch (e) {
      console.error("Failed to copy project path:", e);
    }
  }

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
    try {
      console.log("hideApp called"); // デバッグ用
      // まず window.hide() を試す
      await getCurrentWindow().hide();
      console.log("Window hide completed"); // デバッグ用

      // macOS では app.hide() も試す
      await hide();
      console.log("App hide completed"); // デバッグ用
    } catch (error) {
      console.error("Failed to hide app:", error);
    }
  }

  let searchInputRef = $state<HTMLInputElement>();
  let listContainerRef = $state<HTMLDivElement>();
  // ウインドウフォーカス監視の解除関数
  let unlistenFocus: (() => void) | null = null;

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
      // このアプリは閉じても hide されるだけで onMount は再実行されないため、
      // ウインドウが再表示/フォーカスされるたびに起動中状態を取り直す
      unlistenFocus = await getCurrentWindow().onFocusChanged(
        ({ payload: focused }) => {
          if (focused) {
            loadOpenPaths();
          }
        },
      );
    } catch (e) {
      error = String(e);
    }
  });

  onDestroy(() => {
    unlistenFocus?.();
  });
</script>

<svelte:window on:keydown={handleKeydown} />

<main
  class="h-screen w-full overflow-hidden bg-gray-900 text-white flex flex-col"
>
  <div class="flex flex-col h-full">
    <!-- 検索ボックス（固定） -->
    <div class="flex-shrink-0 p-4 border-b border-gray-700 bg-gray-900">
      <input
        bind:this={searchInputRef}
        bind:value={searchQuery}
        placeholder="Search projects..."
        class="w-full bg-gray-800 text-white px-4 py-2 rounded-lg border border-gray-600 focus:border-blue-500 focus:outline-none"
        oninput={handleSearchInput}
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
              onclick={() => {
                selectedIndex = index;
                clearSearch();
                openVSCode(project);
              }}
              onkeydown={(e) => {
                if (e.key === "Enter") {
                  clearSearch();
                  openVSCode(project);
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
                class="hover-menu absolute right-2 bottom-2 z-10 flex flex-row gap-3 text-xl"
              >
                <button
                  data-annotate="button-vscode"
                  title="Open in VSCode"
                  aria-label="Open in VSCode"
                  onclick={(e) => {
                    e.stopPropagation();
                    openVSCode(project, false);
                  }}
                  class="function-button hover:bg-blue-400!"
                >
                  <i class="bi bi-file-code-fill"></i>
                </button>
                <button
                  data-annotate="button-iterm"
                  title="Open in iTerm"
                  aria-label="Open in iTerm"
                  onclick={(e) => {
                    e.stopPropagation();
                    openITerm(project, false);
                  }}
                  class="function-button hover:bg-green-400!"
                >
                  <i class="bi bi-terminal-fill"></i>
                </button>
                <button
                  data-annotate="button-orca"
                  title={project.is_git_repo
                    ? "Open in Orca"
                    : "Open in Orca (not a git repository)"}
                  aria-label="Open in Orca"
                  aria-disabled={!project.is_git_repo}
                  onclick={(e) => {
                    e.stopPropagation();
                    // git リポジトリでない場合は無効。ここでクリックを握り潰すことで、
                    // 親 (.project-row) の onclick (VSCode 起動) への伝播も確実に防ぐ。
                    if (!project.is_git_repo) return;
                    openOrca(project, false);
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
                  data-annotate="button-github"
                  title="Open GitHub page"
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
                  title="Open GitHub Pull Requests"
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
                  title="Copy project path"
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
      class="flex-shrink-0 p-3 bg-gray-800 border-t border-gray-700 text-sm text-gray-300"
    >
      <div class="text-xs">
        <span class="tip">↑↓: Navigate</span>
        <span class="tip">Enter: VSCode</span>
        <span class="tip">Shift+Enter: iTerm</span>
        <span class="tip">Option+Enter: Both</span>
        <span class="tip">Ctrl+G: GitHub</span>
        <span class="tip">Ctrl+R: Pull Requests</span>
        <span class="tip">Esc Quit</span>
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
