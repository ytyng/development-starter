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
  // The set of root paths of the projects currently open in VSCode.
  // So as not to block drawing the list, it is fetched asynchronously after drawing and used for
  // coloring.
  let openPaths = $state<Set<string>>(new Set());
  let error = $state<string | null>(null);
  let searchQuery = $state("");
  let selectedIndex = $state(0);
  let filteredProjects = $state<ProjectItem[]>([]);
  let debounceTimer: number | null = null;

  // Function that removes symbols and normalizes
  function normalizeString(str: string): string {
    return str.toLowerCase().replace(/[-_\s.]/g, "");
  }

  // Function that runs the filtering
  function performSearch() {
    if (!appData) {
      filteredProjects = [];
      return;
    }
    if (!searchQuery.trim()) {
      filteredProjects = appData.projects;
    } else {
      const normalizedQuery = normalizeString(searchQuery);
      // Prefer prefix matches, then substring matches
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

  // Debounce handler for search input
  function handleSearchInput() {
    if (debounceTimer !== null) {
      clearTimeout(debounceTimer);
    }
    debounceTimer = setTimeout(() => {
      performSearch();
      debounceTimer = null;
    }, 100);
  }

  // Function that clears the search field
  function clearSearch() {
    searchQuery = "";
    selectedIndex = 0;
    performSearch();
  }

  // Keyboard event handler
  async function handleKeydown(event: KeyboardEvent) {
    lastKeydownAt = Date.now();
    cancelFocusRetry();
    // The ESC key is always handled
    if (event.key === "Escape") {
      event.preventDefault();
      clearSearch();
      await hideApp();
      return;
    }

    // Other keys are handled only when the projects are loaded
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
        // When a button has the focus, leave it to that button's own click.
        // Handling it here would override the button's action and launch the selected project.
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

  // Ctrl + letter shortcuts. To make them work even when the search field has the focus,
  // preventDefault suppresses macOS's text editing keys (Ctrl+A: start of line, and so on).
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

  // Orca can handle only git repositories, so anything else opens in VSCode
  function openDefault(project: ProjectItem) {
    if (project.is_git_repo) {
      openOrca(project);
    } else {
      openVSCode(project);
    }
  }

  // The path of the project whose action is running. That row is dimmed with a spinner.
  // While it is not null, other actions are not accepted (prevents double presses).
  let runningActionPath = $state<string | null>(null);
  let actionSequence = 0;
  const ACTION_FEEDBACK_TIMEOUT_MS = 10000;

  // Why the action failed. Shown for a fixed time in the snackbar at the bottom of the screen.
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

  // When the user closed it and when it timed out. Clean up the window that was kept to show the
  // failure
  function dismissSnackbar() {
    hideSnackbar();
    hideIfUnfocusedAndIdle();
  }

  function showSnackbar(message: string) {
    hideSnackbar();
    snackbarMessage = message;
    snackbarTimer = setTimeout(dismissSnackbar, SNACKBAR_DURATION_MS);
  }

  // Runs one action on a project, and hides the window if it succeeds.
  // The search is cleared after hiding. Clearing it first would bring the list back to all items,
  // and the row showing the spinner would scroll off screen.
  async function runAction(
    project: ProjectItem,
    action: () => Promise<unknown>,
  ) {
    if (runningActionPath !== null) return;
    const sequence = ++actionSequence;
    runningActionPath = project.path;
    hideSnackbar();
    // If another action has started after the timeout, an old action that completes late does
    // nothing on screen (so as not to drag in the new action's display, search and window)
    const isLatest = () => actionSequence === sequence;
    const endFeedback = () => {
      if (isLatest()) {
        runningActionPath = null;
        hideIfUnfocusedAndIdle();
      }
    };
    // If an external process does not respond, invoke does not return and the row stays inoperable,
    // so release it after a time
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

  // Fetches the paths of the projects open in VSCode asynchronously.
  // So as not to make drawing the list wait, it is called without await and colors when the result
  // comes back.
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
      // Coloring the running projects is updated asynchronously so as not to block drawing
      loadOpenPaths();
      console.log("Projects reloaded");
      // Restore the focus after reloading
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
    // While hidden, timers are throttled and an old error would seem to remain when shown again, so
    // remove it first
    hideSnackbar();
    try {
      await invoke("hide_window", { onlyIfUnfocused: false });
    } catch (error) {
      console.error("Failed to hide app:", error);
    }
  }

  // Hide when the focus is lost. The window shows in front of other apps on every Space, so if left
  // shown it stays above other apps even while not in use.
  // While an action is running and while a failure is shown, do not hide, so the result can be
  // seen. Call this again when they end
  async function hideIfUnfocusedAndIdle() {
    if (runningActionPath !== null || snackbarMessage !== null) return;
    try {
      await invoke("hide_window", { onlyIfUnfocused: true });
    } catch (error) {
      console.error("Failed to hide app:", error);
    }
  }

  // Even when hidden from outside this screen, such as by the hotkey or the tray, leave no previous
  // state for the next showing.
  // Detach the running action from the screen. Otherwise, if it completes after the window is shown
  // again, it would hide the window shown again or show a failure from the previous showing
  function resetAfterHidden() {
    actionSequence++;
    runningActionPath = null;
    hideSnackbar();
    hideTooltip();
    clearSearch();
  }

  let searchInputRef = $state<HTMLInputElement>();
  let listContainerRef = $state<HTMLDivElement>();
  // Function that stops watching the window focus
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

  // Right after returning from another Space in Mission Control and the like, the window gaining
  // the focus and the WebView accepting key input do not line up and focus() may not work, so try
  // several times with delays.
  // In the DOM the search field can remain the activeElement yet not accept input, so blur it
  // before focusing it again.
  // blur commits or discards uncommitted IME text, so do not refocus if the user has started
  // operating.
  // Tauri's and the DOM's focus notifications arrive in no fixed order, and can also arrive late
  // after a key operation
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

  // A safety net against missing focus on reactivation. Does not interfere while typing or
  // selecting.
  // Moving back a focus that Tab moved into the list would shift the starting point of the next Tab
  // and open an unintended row, so the list is excluded
  function autoFocusIfIdle() {
    if (searchQuery !== "") return;
    if (Date.now() - lastNavigationAt < AUTO_FOCUS_IDLE_MS) return;
    if (listContainerRef?.contains(document.activeElement)) return;
    focusSearchInput();
  }

  // Scroll so that the selected item comes near the center of the scroll area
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
      // This app is only hidden when closed and onMount does not run again, so get the running
      // state again every time the window is shown again or gains the focus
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
      // Run the initial search (show all projects)
      performSearch();
      // Coloring the running projects is updated asynchronously so as not to block drawing
      loadOpenPaths();
      // Focus after the data has loaded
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

  // The native title tooltip makes you wait before it shows, so elements with data-tooltip get our
  // own one shown immediately.
  // So it is not clipped by the list's scroll area, a single one is placed directly under the page
  // with position: fixed.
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

  // For the rightmost buttons the bubble would stick out of the window, so only the body is shifted
  // inward and the pointer keeps pointing at the button
  $effect(() => {
    if (!tooltip || !tooltipRef) return;
    const width = tooltipRef.offsetWidth;
    const maxLeft = window.innerWidth - width - TOOLTIP_MARGIN;
    tooltipLeft = Math.max(TOOLTIP_MARGIN, Math.min(tooltip.anchorX - width / 2, maxLeft));
  });
</script>

<svelte:window
  onkeydown={(e) => {
    // When the search redraws the list, the button the bubble pointed at disappears while the
    // bubble remains, so close it on key input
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
    <!-- Search box (fixed). There is no title bar, so the window is moved by grabbing the area around the input field -->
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

    <!-- Project list (scrollable) -->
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
                // Even if the automatic focus moves back to the search field, make Enter open the
                // row chosen with Tab (including the buttons in the row)
                selectedIndex = index;
              }}
              onkeydown={(e) => {
                // Launching is left to the window's keydown (launching here too would open it
                // twice).
                // Enter with modifier keys is also dispatched on the window side, so only the
                // selection is synced.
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
                  // If the first row sticks out above, the list's scroll area clips it, so keep it
                  // inside the row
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
                    // Disabled if it is not a git repository. Swallowing the click here also
                    // reliably prevents propagation to the parent's (.project-row) onclick (the
                    // default action).
                    if (!project.is_git_repo) return;
                    openOrca(project);
                  }}
                  class={`function-button ${
                    project.is_git_repo
                      ? "hover:bg-cyan-400!"
                      : "opacity-30 cursor-not-allowed"
                  }`}
                >
                  <!-- Orca (com.stablyai.orca) official logo. From the logo.svg bundled in the app bundle.
                       fill is currentColor so that it follows the button's text color.
                       The logo is wide (about 1.57:1), so to avoid letterboxing the size is set to
                       match its aspect ratio. -->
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
                  <!-- Claude logo (Simple Icons, CC0) -->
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
                  <!-- OpenAI logo (Simple Icons, CC0) -->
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

    <!-- Help (fixed) -->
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

  /* Scrollbar style */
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
