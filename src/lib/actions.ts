// The names written in config.toml. Changing one breaks the users' configs
export type ActionName =
  | "orca"
  | "vscode"
  | "beckwell"
  | "claude-desktop"
  | "codex"
  | "astragal"
  | "dagscape"
  | "github"
  | "github-prs"
  | "copy-path";

export interface Action {
  name: ActionName;
  label: string;
  description: string;
  hoverClass: string;
  gitOnly?: boolean;
}

// In the order of the row buttons and the menus
export const ACTIONS: Action[] = [
  { name: "orca", label: "Orca", description: "Open in Orca", hoverClass: "hover:bg-cyan-400!", gitOnly: true },
  { name: "vscode", label: "VSCode", description: "Open in VSCode", hoverClass: "hover:bg-blue-400!" },
  { name: "beckwell", label: "Beckwell", description: "Open in Beckwell", hoverClass: "hover:bg-indigo-400!" },
  { name: "claude-desktop", label: "Claude Desktop", description: "Open in Claude Desktop", hoverClass: "hover:bg-orange-300!" },
  { name: "codex", label: "ChatGPT (Codex)", description: "Open in ChatGPT (Codex)", hoverClass: "hover:bg-emerald-400!" },
  { name: "astragal", label: "Astragal", description: "Open in Astragal", hoverClass: "hover:bg-green-400!" },
  { name: "dagscape", label: "Dagscape", description: "Open in Dagscape", hoverClass: "hover:bg-amber-400!", gitOnly: true },
  { name: "github", label: "GitHub", description: "Open GitHub page", hoverClass: "hover:bg-purple-400!" },
  { name: "github-prs", label: "Pull Requests", description: "Open GitHub Pull Requests", hoverClass: "hover:bg-orange-400!" },
  { name: "copy-path", label: "Copy path", description: "Copy project path", hoverClass: "hover:bg-yellow-400!" },
];

// Copying the path does not open the project, so it cannot be a default action
export const DEFAULT_ACTION_CHOICES = ACTIONS.filter(
  (action) => action.name !== "copy-path",
);

export interface UserConfig {
  // Absolute path of the project -> name of its default action. It can be a hand-written name that this
  // app does not know
  default_actions: Record<string, string>;
  menu_actions: string[];
}

interface Project {
  path: string;
  is_git_repo: boolean;
}

export const isAvailable = (action: Action, project: Project) =>
  !action.gitOnly || project.is_git_repo;

// The default action of a project without a setting. Orca can handle only git repositories, so anything
// else opens in VSCode
export function builtinDefaultAction(project: Project): Action {
  const name = project.is_git_repo ? "orca" : "vscode";
  return ACTIONS.find((action) => action.name === name)!;
}

// The config is shared between machines, so it can name an action that is unavailable on this one (the
// folder is not a git repository here, for example)
export const chosenDefaultAction = (config: UserConfig, project: Project) =>
  DEFAULT_ACTION_CHOICES.find(
    (action) =>
      action.name === config.default_actions[project.path] &&
      isAvailable(action, project),
  );

export const defaultAction = (config: UserConfig, project: Project): Action =>
  chosenDefaultAction(config, project) ?? builtinDefaultAction(project);

// The default action of a project, only when it differs from the built-in one. Writing the built-in one
// into the config changes nothing, so that is not a change
export function changedDefaultAction(config: UserConfig, project: Project) {
  const action = defaultAction(config, project);
  return action === builtinDefaultAction(project) ? undefined : action;
}
