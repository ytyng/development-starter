<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { listen } from "@tauri-apps/api/event";
  import { onMount, onDestroy } from "svelte";
  import ActionIcon from "$lib/ActionIcon.svelte";
  import {
    ACTIONS,
    DEFAULT_ACTION_CHOICES,
    builtinDefaultAction,
    changedDefaultAction,
    chosenDefaultAction,
    defaultAction,
    isAvailable,
    type ActionName,
    type UserConfig,
  } from "$lib/actions";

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
    if (menu) {
      handleMenuKeydown(event);
      return;
    }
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
          run("vscode", currentProject);
        } else if (event.altKey) {
          run("beckwell", currentProject);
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
  const ctrlShortcuts: Record<string, ActionName> = {
    o: "orca",
    v: "vscode",
    b: "beckwell",
    a: "astragal",
    d: "dagscape",
    c: "claude-desktop",
    g: "codex",
    h: "github",
    r: "github-prs",
  };

  function handleCtrlShortcut(event: KeyboardEvent, project: ProjectItem) {
    const name = ctrlShortcuts[event.key.toLowerCase()];
    const action = ACTIONS.find((action) => action.name === name);
    if (!action) return;
    event.preventDefault();
    if (isAvailable(action, project)) run(action.name, project);
  }

  // Until it is read, and when it cannot be read, the built-in defaults apply
  let userConfig = $state<UserConfig>({ default_actions: {}, menu_actions: [] });
  let buttonActions = $derived(
    ACTIONS.filter((action) => !userConfig.menu_actions.includes(action.name)),
  );
  let menuActions = $derived(
    ACTIONS.filter((action) => userConfig.menu_actions.includes(action.name)),
  );
  let selectedProject = $derived(filteredProjects[selectedIndex]);

  // The file is written by hand, so show the error to make mistakes noticeable. The config read before
  // stays in use
  const loadUserConfig = () =>
    updateUserConfig(invoke<UserConfig>("get_user_config"));

  // The read or the write of the config that is under way
  let configUpdate: Promise<void> = Promise.resolve();

  function updateUserConfig(result: Promise<UserConfig>) {
    configUpdate = result.then(
      (config) => {
        userConfig = config;
      },
      (e) => showSnackbar(String(e)),
    );
    return configUpdate;
  }

  function openDefault(project: ProjectItem) {
    runAction(project, async () => {
      // Enter right after choosing another default action, or right after the window is shown, must not
      // run the previous one
      await configUpdate;
      await perform(defaultAction(userConfig, project).name, project);
    });
  }

  // The menu of the ⋯ button. So it is not clipped by the list's scroll area, it is placed directly
  // under the page with position: fixed
  let menu = $state<{
    project: ProjectItem;
    anchor: DOMRect;
    choosingDefault: boolean;
  } | null>(null);
  let menuRef = $state<HTMLDivElement>();
  let menuPosition = $state({ left: 0, top: 0 });
  const MENU_MARGIN = 4;

  function openMenu(project: ProjectItem, button: HTMLElement) {
    hideTooltip();
    menu = {
      project,
      anchor: button.getBoundingClientRect(),
      choosingDefault: false,
    };
  }

  function closeMenu() {
    if (!menu) return;
    menu = null;
    focusSearchInput();
  }

  const menuItems = () =>
    Array.from(
      menuRef?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ??
        [],
    );

  // Each time the contents of the menu change, place it again so that it stays inside the window, and
  // focus the first item
  $effect(() => {
    if (!menu || !menuRef) return;
    void menu.choosingDefault;
    void menuActions;
    const { offsetWidth: width, offsetHeight: height } = menuRef;
    const { right, top, bottom } = menu.anchor;
    const below = bottom + MENU_MARGIN;
    const fitsBelow = below + height + MENU_MARGIN <= window.innerHeight;
    menuPosition = {
      left: Math.max(MENU_MARGIN, right - width),
      top: fitsBelow
        ? below
        : Math.max(MENU_MARGIN, top - MENU_MARGIN - height),
    };
    menuItems()[0]?.focus({ preventScroll: true });
  });

  // While the menu is open, the list behind it and the shortcuts do not react
  function handleMenuKeydown(event: KeyboardEvent) {
    const isEnterOrSpace = event.key === "Enter" || event.key === " ";
    // Left to the click of the item's own button
    if (isEnterOrSpace && event.target instanceof HTMLButtonElement) return;
    event.preventDefault();
    if (event.key === "Escape") {
      closeMenu();
      return;
    }
    const isNext =
      event.key === "ArrowDown" ||
      (event.key === "Tab" && !event.shiftKey) ||
      (event.ctrlKey && event.key === "n");
    const isPrevious =
      event.key === "ArrowUp" ||
      (event.key === "Tab" && event.shiftKey) ||
      (event.ctrlKey && event.key === "p");
    if (!isNext && !isPrevious) return;
    const items = menuItems();
    const current = items.indexOf(document.activeElement as HTMLButtonElement);
    const next = isNext
      ? (current + 1) % items.length
      : (Math.max(current, 0) - 1 + items.length) % items.length;
    items[next]?.focus();
  }

  // null removes the setting and goes back to the built-in default
  function setDefaultAction(project: ProjectItem, action: ActionName | null) {
    updateUserConfig(
      invoke<UserConfig>("set_default_action", {
        projectPath: project.path,
        action,
      }),
    );
    closeMenu();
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

  const COMMANDS: Record<Exclude<ActionName, "copy-path">, string> = {
    orca: "open_orca",
    vscode: "open_vscode",
    beckwell: "open_beckwell",
    "claude-desktop": "open_claude_desktop",
    codex: "open_codex",
    astragal: "open_astragal",
    dagscape: "open_dagscape",
    github: "open_github",
    "github-prs": "open_github_prs",
  };

  function perform(name: ActionName, project: ProjectItem): Promise<unknown> {
    if (name === "copy-path") {
      return navigator.clipboard.writeText(project.path);
    }
    return invoke(COMMANDS[name], {
      projectPath: project.path,
      // Used by open_vscode only
      hasWorkspaceFile: project.has_workspace_file,
    });
  }

  const run = (name: ActionName, project: ProjectItem) =>
    runAction(project, () => perform(name, project));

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
        if (searchInputRef && !menu) {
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
    menu = null;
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
        if (composing || menu || lastKeydownAt >= scheduledAt) return;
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
    if (searchQuery !== "" || menu) return;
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
            loadUserConfig();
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
    // Read before the list. Otherwise Enter right after the list appears would ignore the config
    await loadUserConfig();
    try {
      appData = await invoke<AppData>("get_projects");
      // Run the initial search (show all projects)
      performSearch();
      // Coloring the running projects is updated asynchronously so as not to block drawing
      loadOpenPaths();
      // Focus after the data has loaded
      setTimeout(() => {
        if (searchInputRef && !menu) {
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

{#if menu}
  {@const project = menu.project}
  {@const chosen = chosenDefaultAction(userConfig, project)}
  <!-- A click outside the menu only closes it. If it reached the row below, that project would open -->
  <div
    data-annotate="menu-backdrop"
    class="fixed inset-0 z-40"
    role="presentation"
    onclick={closeMenu}
  ></div>
  <div
    bind:this={menuRef}
    data-annotate="menu-project"
    role="menu"
    class="fixed z-50 flex flex-col max-h-[calc(100vh-8px)] overflow-y-auto rounded-lg border border-gray-600 bg-gray-800 py-1 text-sm text-white shadow-lg"
    style:left="{menuPosition.left}px"
    style:top="{menuPosition.top}px"
  >
    {#if menu.choosingDefault}
      <div class="px-3 py-1 text-xs text-gray-400">
        Default action for {project.name}
      </div>
      <button
        data-annotate="menu-default-reset"
        role="menuitemradio"
        aria-checked={!chosen}
        class="menu-item"
        onclick={() => setDefaultAction(project, null)}
      >
        <span class="menu-icon"
          >{#if !chosen}<i class="bi bi-check-lg"></i>{/if}</span
        >
        Reset to default ({builtinDefaultAction(project).label})
      </button>
      <hr class="my-1 border-gray-600" />
      {#each DEFAULT_ACTION_CHOICES as action (action.name)}
        <button
          data-annotate="menu-default-{action.name}"
          role="menuitemradio"
          aria-checked={chosen === action}
          disabled={!isAvailable(action, project)}
          class="menu-item"
          onclick={() => setDefaultAction(project, action.name)}
        >
          <span class="menu-icon"
            >{#if chosen === action}<i class="bi bi-check-lg"></i>{/if}</span
          >
          <span class="menu-icon"><ActionIcon name={action.name} /></span>
          {action.label}
        </button>
      {/each}
    {:else}
      {#each menuActions as action (action.name)}
        <button
          data-annotate="menu-{action.name}"
          role="menuitem"
          disabled={!isAvailable(action, project)}
          class="menu-item"
          onclick={() => {
            // project is read through menu, so pass it on before closing
            run(action.name, project);
            closeMenu();
          }}
        >
          <span class="menu-icon"><ActionIcon name={action.name} /></span>
          {action.description}
        </button>
      {/each}
      {#if menuActions.length > 0}
        <hr class="my-1 border-gray-600" />
      {/if}
      <button
        data-annotate="menu-default-action"
        role="menuitem"
        class="menu-item"
        onclick={() => {
          if (menu) menu.choosingDefault = true;
        }}
      >
        <span class="menu-icon"><i class="bi bi-star"></i></span>
        Default action...
      </button>
    {/if}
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
            {@const changedDefault = changedDefaultAction(userConfig, project)}
            <div
              data-index={index}
              class="project-row px-4 py-3 border-b border-gray-700 hover:bg-gray-800 cursor-pointer flex items-center justify-between relative"
              class:bg-blue-600={selectedIndex === index}
              class:hover:bg-blue-700={selectedIndex === index}
              class:menu-open={menu?.project.path === project.path}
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
                  {#if changedDefault}
                    <span
                      data-annotate="badge-default-action"
                      data-tooltip="Default action: {changedDefault.label}"
                      class="flex flex-shrink-0 items-center gap-1 text-[10px] leading-none uppercase tracking-wide text-teal-200 border border-teal-200/60 rounded px-1.5 py-0.5"
                      ><i class="bi bi-arrow-return-left" aria-hidden="true"
                      ></i>{changedDefault.label}</span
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
                {#each buttonActions as action (action.name)}
                  {@const available = isAvailable(action, project)}
                  <button
                    data-annotate="button-{action.name}"
                    data-tooltip={available
                      ? action.description
                      : `${action.description} (not a git repository)`}
                    aria-label={action.description}
                    aria-disabled={!available}
                    onclick={(e) => {
                      // Also when unavailable: otherwise the parent's (.project-row) onclick would run the
                      // default action
                      e.stopPropagation();
                      if (available) run(action.name, project);
                    }}
                    class={`function-button ${
                      available
                        ? action.hoverClass
                        : "opacity-30 cursor-not-allowed"
                    } ${action === changedDefault ? "bg-teal-200!" : ""}`}
                  >
                    <ActionIcon name={action.name} />
                  </button>
                {/each}
                <button
                  data-annotate="button-more"
                  data-tooltip="More"
                  aria-label="More"
                  aria-haspopup="menu"
                  aria-expanded={menu?.project.path === project.path}
                  onclick={(e) => {
                    e.stopPropagation();
                    selectedIndex = index;
                    openMenu(project, e.currentTarget);
                  }}
                  class={`function-button hover:bg-gray-400! ${
                    // The button of the default action is in this menu
                    changedDefault && menuActions.includes(changedDefault)
                      ? "bg-teal-200!"
                      : ""
                  }`}
                >
                  <i class="bi bi-three-dots"></i>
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
        <span class="tip" data-annotate="tip-default-action"
          >Enter: {selectedProject
            ? defaultAction(userConfig, selectedProject).label
            : "Open"}</span
        >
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
    &:hover,
    &.menu-open {
      .hover-menu {
        display: flex;
      }
    }
  }
  .menu-item {
    @apply flex items-center gap-2 px-3 py-1.5 text-left whitespace-nowrap cursor-pointer hover:bg-gray-700 focus:bg-gray-700 focus:outline-none disabled:opacity-30 disabled:cursor-not-allowed;
  }
  .menu-icon {
    @apply flex w-5 flex-shrink-0 items-center justify-center text-base;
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
