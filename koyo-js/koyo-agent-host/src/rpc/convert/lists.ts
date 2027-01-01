import { create } from "@bufbuild/protobuf";

import * as chat from "../../gen/koyo/chat/v1/chat_pb";
import * as pb from "../../gen/koyo/chat/v1/records_pb";
import type { CliChatSummary, CliPreferences, CliStatus } from "../../protocol/cli";
import type { ThreadsEvent } from "../../protocol/events";
import type { AccountLimits, LimitWindow } from "../../protocol/limits";
import type { Catalog, Preferences, ProviderStatus } from "../../protocol/methods";
import type { ThreadSummary } from "../../protocol/model";
import {
  BRIEF,
  CLI_CHAT_STATE,
  CLI_SETUP,
  EFFORT,
  LIMIT_STATUS,
  LIMIT_WINDOW,
  MODE,
  NOTICE_LEVEL,
  PROVIDER_STATE,
  REQUEST_KIND,
  THREAD_STATUS,
} from "./enums";
import { wireBeside } from "./thread";
import { countOrNone, orNone, orNull } from "./values";

/** A chat as lists show it, as the wire has it. */
export function wireSummary(summary: ThreadSummary): pb.ThreadSummary {
  return create(pb.ThreadSummarySchema, {
    id: summary.id,
    cwd: summary.cwd,
    title: summary.title,
    provider: summary.provider,
    model: orNone(summary.model),
    effort: EFFORT.wireOrNone(summary.effort),
    fast: summary.fast,
    permission: MODE.wireOrNone(summary.permission),
    plan: summary.plan,
    status: THREAD_STATUS.wire(summary.status),
    needs: REQUEST_KIND.wireOrNone(summary.needs),
    beside: wireBeside(summary.beside),
    queued: BigInt(summary.queued),
    unread: summary.unread,
    tabOpen: summary.tabOpen,
    updatedAt: summary.updatedAt,
    brief: BRIEF.wireOrNone(summary.brief),
    said: orNone(summary.said),
    contextWindow: countOrNone(summary.contextWindow),
  });
}

function wireWindow(window: LimitWindow | null): pb.LimitWindow | undefined {
  return window === null
    ? undefined
    : create(pb.LimitWindowSchema, {
        utilization: window.utilization,
        resetsAt: window.resetsAt,
        status: LIMIT_STATUS.wireOrNone(window.status),
      });
}

export function wireLimits(limits: AccountLimits): pb.AccountLimits {
  return create(pb.AccountLimitsSchema, {
    provider: limits.provider,
    account: orNone(limits.account),
    status: LIMIT_STATUS.wire(limits.status),
    window: LIMIT_WINDOW.wireOrNone(limits.window),
    utilization: orNone(limits.utilization),
    resetsAt: orNone(limits.resetsAt),
    fiveHour: wireWindow(limits.fiveHour),
    sevenDay: wireWindow(limits.sevenDay),
  });
}

export function wireCliSummary(summary: CliChatSummary): pb.CliChatSummary {
  return create(pb.CliChatSummarySchema, {
    chat: summary.chat,
    provider: summary.provider,
    state: CLI_CHAT_STATE.wire(summary.state),
    title: orNone(summary.title),
    said: orNone(summary.said),
    beside: wireBeside(summary.beside),
  });
}

/** A change to the chats as lists show them, as `FollowThreads` tells it. */
export function wireThreadsEvent(event: ThreadsEvent): chat.ThreadsEvent {
  switch (event.kind) {
    case "summary": {
      return create(chat.ThreadsEventSchema, {
        kind: { case: "summary", value: wireSummary(event.summary) },
      });
    }
    case "removed": {
      return create(chat.ThreadsEventSchema, { kind: { case: "removed", value: event.threadId } });
    }
    case "folderHeld": {
      const value = { cwd: event.cwd, held: event.held };
      return create(chat.ThreadsEventSchema, { kind: { case: "folderHeld", value } });
    }
    case "providersChanged": {
      return create(chat.ThreadsEventSchema, { kind: { case: "providersChanged", value: {} } });
    }
    case "accountLimits": {
      return create(chat.ThreadsEventSchema, {
        kind: { case: "accountLimits", value: wireLimits(event.limits) },
      });
    }
    case "cliSummary": {
      return create(chat.ThreadsEventSchema, {
        kind: { case: "cliSummary", value: wireCliSummary(event.summary) },
      });
    }
    case "notice": {
      const value = { level: NOTICE_LEVEL.wire(event.level), message: event.message };
      return create(chat.ThreadsEventSchema, { kind: { case: "notice", value } });
    }
  }
}

function wireCli(status: CliStatus | null): pb.CliStatus | undefined {
  return status === null
    ? undefined
    : create(pb.CliStatusSchema, {
        program: status.program,
        adds: status.adds,
        arguments: status.arguments,
        setup: CLI_SETUP.wireOrNone(status.setup),
        instructions: orNone(status.instructions),
        takesChoices: status.takesChoices,
      });
}

export function wireProvider(status: ProviderStatus): pb.ProviderStatus {
  const { account, chatView } = status;
  return create(pb.ProviderStatusSchema, {
    provider: status.provider,
    name: status.name,
    state: PROVIDER_STATE.wire(status.state),
    executable: orNone(status.executable),
    version: orNone(status.version),
    account: account === null
      ? undefined
      : { email: orNone(account.email), plan: orNone(account.plan) },
    message: orNone(status.message),
    authMethod: orNone(status.authMethod),
    installCommand: orNone(status.installCommand),
    signInCommand: orNone(status.signInCommand),
    chatView: chatView === null
      ? undefined
      : { capabilities: chatView.capabilities, instructions: orNone(chatView.instructions) },
    cli: wireCli(status.cli),
  });
}

export function wireCatalog(catalog: Catalog): chat.Catalog {
  return create(chat.CatalogSchema, {
    models: catalog.models.map((model) => ({
      id: model.id,
      name: model.name,
      label: model.label,
      runs: orNone(model.runs),
      efforts: model.efforts.map((effort) => EFFORT.wire(effort)),
      fast: model.fast,
      auto: model.auto,
      contextWindows: (model.contextWindows ?? []).map((tokens) => BigInt(tokens)),
    })),
    commands: catalog.commands.map((command) => ({
      name: command.name,
      description: command.description,
      argumentHint: orNone(command.argumentHint),
    })),
    defaultMode: MODE.wireOrNone(catalog.defaultMode),
    defaultModel: orNone(catalog.defaultModel),
  });
}

function readCli(wire: chat.CliPreferences): CliPreferences {
  return {
    model: orNull(wire.model),
    effort: EFFORT.readOrNone(wire.effort, "An effort"),
    mode: MODE.readOrNone(wire.mode, "A mode"),
  };
}

/** The person's preferences the wire carries. */
export function readPreferences(wire: chat.Preferences | undefined): Preferences {
  const preferences = wire ?? create(chat.PreferencesSchema, { instructions: true });
  return {
    defaultMode: MODE.readOrNone(preferences.defaultMode, "A mode"),
    koyoTools: preferences.koyoTools,
    progress: preferences.progress,
    instructions: preferences.instructions,
    cli: Object.fromEntries(Object.entries(preferences.cli)
      .map(([provider, cli]) => [provider, readCli(cli)])),
  };
}
