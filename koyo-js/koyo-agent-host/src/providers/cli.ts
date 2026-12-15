import type { CliChatState, CliConfig, CliStatus, Launch } from "../protocol/cli";
import type { Beside, Mode, ProviderId } from "../protocol/model";
import type { Config } from "./provider";
import type { Env } from "./shared/environment";

/**
 * The host's own Koyo (`--koyo`): its program, which a chat's CLI runs again to say what it does
 * (`koyo cli-chat report`) and for Koyo's tools, the data folder the host is in, and, for a chat
 * in a Cloud worktree's container, the container's door, the one way its CLI reaches the host.
 */
export interface Koyo {
  readonly program: string;
  readonly dataDir: string;
  /** The door of the container a chat runs in (`Places.door`); `null` for one here. */
  readonly door: string | null;
}

/** A chat to start in its provider's own CLI. */
export interface CliChat {
  readonly cwd: string;
  /** The conversation it's in, once its CLI reported one; `null` starts a new one. */
  readonly conversation: string | null;
  /** What the person asked it as they opened it, to start with; `null` starts it waiting. */
  readonly ask: string | null;
  readonly koyo: Koyo;
  /** The provider's own folder among the host's, for the files its CLI is started with. */
  readonly files: string;
}

/** What something a chat's CLI reported says of the chat; what's left out stays as it was. */
export interface CliReport {
  readonly state?: CliChatState | undefined;
  readonly conversation?: string | undefined;
  readonly title?: string | undefined;
  readonly said?: string | undefined;
  /** What its CLI runs beside its turn now, when the report says. */
  readonly beside?: Beside | undefined;
  /** The permission mode its CLI is in now, which the person may change under a running chat. */
  readonly mode?: Mode | undefined;
  /** What the reporter prints for the CLI to read. */
  readonly output: string;
}

/**
 * A provider's own CLI as a chat in one of Koyo's terminals, for the providers that have one:
 * how it starts under Koyo's settings as the provider follows them, and what it reports.
 */
export interface ProviderCli {
  /**
   * How its chats run in it now, with the files it's started with in the folder `files`;
   * `null` while they can't.
   */
  readonly status: (files: string) => Promise<CliStatus | null>;
  /** What starts it as `chat`, or why nothing does. */
  readonly launch: (chat: CliChat) => Promise<Launch>;
  /**
   * What its `event`, with the `payload` it gave the reporter, says of the chat, whose CLI last
   * said it's in `mode`; `null` before it said.
   */
  readonly report: (event: string, payload: unknown, mode: Mode | null) => CliReport;
  /**
   * Sets Koyo up in the CLI itself as `koyo` has it, from the folder `files`, or takes it out
   * (`on` false): for a CLI whose chats have Koyo's tools only so (`CliStatus.setup`).
   */
  readonly setup?: (on: boolean, koyo: Koyo, files: string) => Promise<void>;
}

/**
 * The variable that holds a chat's id in the environment of its CLI (`koyo cli-chat run` sets
 * it), which the CLI hands to the hooks and servers it starts.
 */
export const CHAT_ENV = "KOYO_CLI_CHAT";

/** How long a CLI's hook may take to report, in seconds, so a host that hangs holds no turn up. */
export const HOOK_SECONDS = 5;

/** What's said of a chat by something that says nothing of it. */
export const NOTHING_REPORTED: CliReport = { output: "" };

/** The settings of a provider's CLI that Koyo's settings don't name: it starts as it comes. */
const AS_IT_COMES: CliConfig = {
  model: null,
  effort: null,
  mode: null,
  arguments: [],
  environment: {},
};

/** What Koyo's settings say of provider `id`'s own CLI. */
export function cliConfig(config: Config, id: ProviderId): CliConfig {
  return config.cli[id] ?? AS_IT_COMES;
}

/** The mode a provider's CLI starts in: its own setting, else the one of all chats. */
export function cliMode(config: Config, id: ProviderId): Mode | null {
  return cliConfig(config, id).mode ?? config.defaultMode;
}

/**
 * What the person chose for a provider's CLI, as the arguments every CLI Koyo starts takes
 * them: the model, the effort, then their own words, last so theirs win.
 */
export function ownArgs(config: Config, id: ProviderId): string[] {
  const { model, effort, arguments: own } = cliConfig(config, id);
  return [
    ...(model === null ? [] : ["--model", model]),
    ...(effort === null ? [] : ["--effort", effort]),
    ...own,
  ];
}

/** The environment a provider's CLI starts in: the login shell's, then the person's over it. */
export function cliEnv(login: Env, config: Config, id: ProviderId): Env {
  return { ...login, ...cliConfig(config, id).environment };
}

export function refused(message: string): Launch {
  return { state: "refused", message };
}

/** `text` as one word of a command line a shell reads. */
export function shellQuoted(text: string): string {
  return `'${text.replaceAll("'", String.raw`'\''`)}'`;
}

/**
 * The command line that reports `event` of `provider`'s CLI to the host `koyo` serves: here, the
 * host of its data folder; in a container, through the container's door.
 */
export function reporter(koyo: Koyo, provider: ProviderId, event: string): string {
  const host = koyo.door === null ? ["--data-dir", koyo.dataDir] : ["--door", koyo.door];
  const words = [koyo.program, "cli-chat", "report", provider, event, ...host];
  return words.map(shellQuoted).join(" ");
}
