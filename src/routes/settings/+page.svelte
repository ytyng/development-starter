<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import ActionIcon from "$lib/ActionIcon.svelte";
  import { ACTIONS, type ActionName, type UserConfig } from "$lib/actions";

  interface Combination {
    key: string;
    ctrl: boolean;
    alt: boolean;
    shift: boolean;
    cmd: boolean;
  }

  interface SettingsView {
    hotkey: (Combination & { label: string }) | null;
    hotkey_problem: string | null;
    show_window_on_launch: boolean;
    launch_at_login: boolean;
  }

  // The key choices. The value is the same as the key name that Rust's hotkey::combination returns
  const NO_KEY = "";
  const named = (pairs: [string, string][]) =>
    pairs.map(([value, label]) => ({ value, label }));
  const sequence = (length: number, value: (index: number) => string) =>
    Array.from({ length }, (_, index) => {
      const name = value(index);
      return { value: name, label: name.toUpperCase() };
    });
  const KEYS = [
    ...named([
      ["space", "Space"],
      ["enter", "Enter"],
      ["tab", "Tab"],
      ["escape", "Esc"],
      ["arrowup", "↑"],
      ["arrowdown", "↓"],
      ["arrowleft", "←"],
      ["arrowright", "→"],
    ]),
    ...sequence(26, (index) => String.fromCharCode(97 + index)),
    ...sequence(10, (index) => String(index)),
    ...sequence(12, (index) => `f${index + 1}`),
    ...named([
      ["minus", "-"],
      ["equal", "="],
      ["bracketleft", "["],
      ["bracketright", "]"],
      ["backslash", "\\"],
      ["semicolon", ";"],
      ["quote", "'"],
      ["comma", ","],
      ["period", "."],
      ["slash", "/"],
      ["backquote", "`"],
    ]),
  ];
  // The modifier key names follow the legends on the OS's keyboards (the same as hotkey::ALT_LABEL
  // / SUPER_LABEL on the Rust side)
  const IS_MAC = navigator.userAgent.includes("Mac");
  const MODIFIERS: { name: "ctrl" | "alt" | "shift" | "cmd"; label: string }[] =
    [
      { name: "ctrl", label: "Ctrl" },
      { name: "alt", label: IS_MAC ? "Option" : "Alt" },
      { name: "shift", label: "Shift" },
      { name: "cmd", label: IS_MAC ? "Cmd" : "Win" },
    ];

  const NO_HOTKEY: Combination = {
    key: NO_KEY,
    ctrl: false,
    alt: false,
    shift: false,
    cmd: false,
  };

  let settings = $state<SettingsView | null>(null);
  let error = $state<string | null>(null);
  // The combination being chosen. It is not applied until Apply is pressed.
  // Applying on every choice would register the combinations in between as the hotkey
  let chosen = $state<Combination>({ ...NO_HOTKEY });

  function combinationOf(view: SettingsView): Combination {
    if (!view.hotkey) return { ...NO_HOTKEY };
    const { key, ctrl, alt, shift, cmd } = view.hotkey;
    return { key, ctrl, alt, shift, cmd };
  }

  const same = (a: Combination, b: Combination) =>
    a.key === b.key &&
    (a.key === NO_KEY ||
      (a.ctrl === b.ctrl &&
        a.alt === b.alt &&
        a.shift === b.shift &&
        a.cmd === b.cmd));

  // When it could not be registered (another app was using it, etc.), allow retrying with Apply
  // even with the same combination
  let changed = $derived(
    settings !== null &&
      (!same(chosen, combinationOf(settings)) ||
        settings.hotkey_problem !== null),
  );
  // Also allow choosing it when the settings file was written by hand and uses a key that is not
  // among the choices
  let keys = $derived(
    chosen.key === NO_KEY || KEYS.some((key) => key.value === chosen.key)
      ? KEYS
      : [...KEYS, { value: chosen.key, label: chosen.key }],
  );

  // Calls a command that changes a setting and shows the current settings it returns. true if it
  // could be changed
  async function apply(command: string, args: Record<string, unknown> = {}) {
    try {
      settings = await invoke<SettingsView>(command, args);
      error = null;
      return true;
    } catch (e) {
      error = String(e);
      return false;
    }
  }

  async function applyHotkey() {
    const combination = chosen.key === NO_KEY ? null : chosen;
    if ((await apply("set_hotkey", { combination })) && settings) {
      chosen = combinationOf(settings);
    }
  }

  // A checkbox changes its look as soon as it is clicked, so when the setting could not be changed,
  // put it back to the setting's value
  async function toggle(
    input: HTMLInputElement,
    command: string,
    key: "show_window_on_launch" | "launch_at_login",
  ) {
    await apply(command, { enabled: input.checked });
    if (settings) {
      input.checked = settings[key];
    }
  }

  // The settings in config.toml. A hand-written mistake makes it unreadable, so its error is shown apart
  // from the other settings
  let userConfig = $state<UserConfig | null>(null);
  let userConfigError = $state<string | null>(null);

  async function applyUserConfig(
    command: string,
    args: Record<string, unknown> = {},
  ) {
    try {
      userConfig = await invoke<UserConfig>(command, args);
      userConfigError = null;
    } catch (e) {
      userConfigError = String(e);
    }
  }

  async function toggleInMenu(input: HTMLInputElement, action: ActionName) {
    await applyUserConfig("set_action_in_menu", {
      action,
      inMenu: input.checked,
    });
    input.checked = userConfig?.menu_actions.includes(action) ?? false;
  }

  // Reads the current settings, throws away a half-chosen combination and matches the current
  // hotkey
  async function load() {
    applyUserConfig("get_user_config");
    if ((await apply("get_settings")) && settings) {
      chosen = combinationOf(settings);
    }
  }

  onMount(() => {
    load();
    // Closing this window only hides it and the page remains, so reload when it is opened again
    listen("settings-shown", load);
    // config.toml can be edited while this window stays open
    window.addEventListener("focus", () => applyUserConfig("get_user_config"));
  });
</script>

<main
  data-annotate="settings"
  class="h-screen w-full overflow-hidden bg-gray-900 text-white flex flex-col"
>
  <div class="flex-1 min-h-0 overflow-y-auto p-6 flex flex-col gap-6">
    {#if settings}
      <div class="flex flex-col gap-2">
        <div class="font-medium">Hotkey</div>
        <div class="text-xs text-gray-400">
          Shows or hides the window from any application. Current:
          <span data-annotate="hotkey-current" class="text-gray-200"
            >{settings.hotkey?.label ?? "none"}</span
          >
        </div>
        <div class="flex flex-wrap items-center gap-3">
          {#each MODIFIERS as modifier}
            <label
              class="flex items-center gap-2 cursor-pointer"
              class:opacity-40={chosen.key === NO_KEY}
            >
              <input
                type="checkbox"
                data-annotate="checkbox-hotkey-{modifier.name}"
                disabled={chosen.key === NO_KEY}
                bind:checked={chosen[modifier.name]}
              />
              {modifier.label}
            </label>
          {/each}
          <select
            data-annotate="select-hotkey-key"
            aria-label="Key"
            class="bg-gray-800 px-2 py-1 rounded-lg border border-gray-600 focus:border-blue-500 focus:outline-none"
            bind:value={chosen.key}
          >
            <option value={NO_KEY}>No hotkey</option>
            {#each keys as key}
              <option value={key.value}>{key.label}</option>
            {/each}
          </select>
          <button
            data-annotate="button-hotkey-apply"
            class="px-3 py-1 rounded-lg border border-gray-600 cursor-pointer hover:bg-gray-700 disabled:opacity-30 disabled:cursor-not-allowed"
            disabled={!changed}
            onclick={applyHotkey}
          >
            Apply
          </button>
        </div>
        {#if settings.hotkey_problem}
          <div
            data-annotate="hotkey-problem"
            role="alert"
            class="text-sm text-red-400"
          >
            {settings.hotkey_problem}
          </div>
        {/if}
      </div>

      <label class="flex items-start gap-3 cursor-pointer">
        <input
          type="checkbox"
          data-annotate="checkbox-show-window-on-launch"
          class="mt-1"
          checked={settings.show_window_on_launch}
          onchange={(e) =>
            toggle(
              e.currentTarget,
              "set_show_window_on_launch",
              "show_window_on_launch",
            )}
        />
        <div class="flex flex-col gap-1">
          <div class="font-medium">Show the main window on launch</div>
          <div class="text-xs text-gray-400">
            When off, the app starts in the menu bar without a window.
          </div>
        </div>
      </label>

      <label class="flex items-start gap-3 cursor-pointer">
        <input
          type="checkbox"
          data-annotate="checkbox-launch-at-login"
          class="mt-1"
          checked={settings.launch_at_login}
          onchange={(e) =>
            toggle(e.currentTarget, "set_launch_at_login", "launch_at_login")}
        />
        <div class="flex flex-col gap-1">
          <div class="font-medium">Launch at login</div>
          <div class="text-xs text-gray-400">
            Starts the app when you log in.
          </div>
        </div>
      </label>

      <div class="flex flex-col gap-2">
        <div class="font-medium">Actions in the ⋯ menu</div>
        <div class="text-xs text-gray-400">
          Checked actions move from the row buttons into the ⋯ menu. Saved in
          ~/.config/development-starter/config.toml.
        </div>
        {#if userConfig}
          <div class="flex flex-wrap gap-x-5 gap-y-2">
            {#each ACTIONS as action (action.name)}
              <label class="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  data-annotate="checkbox-in-menu-{action.name}"
                  checked={userConfig.menu_actions.includes(action.name)}
                  onchange={(e) => toggleInMenu(e.currentTarget, action.name)}
                />
                <ActionIcon name={action.name} />
                {action.label}
              </label>
            {/each}
          </div>
        {/if}
        {#if userConfigError}
          <div
            data-annotate="user-config-error"
            role="alert"
            class="text-sm text-red-400 break-words whitespace-pre-wrap"
          >
            {userConfigError}
          </div>
        {/if}
      </div>
    {/if}

    {#if error}
      <div
        data-annotate="settings-error"
        role="alert"
        class="text-sm text-red-400 break-words whitespace-pre-wrap"
      >
        {error}
      </div>
    {/if}
  </div>
</main>
