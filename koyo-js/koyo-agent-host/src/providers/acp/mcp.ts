import type { SessionSpec } from "../provider";
import type { AcpMcpServer } from "./schema";

export function koyoMcpServers(spec: SessionSpec): AcpMcpServer[] {
  const server = spec.koyoTools;
  if (server === null) {
    return [];
  }
  return [{
    name: "koyo",
    command: server.command,
    args: [...server.args],
    env: [{ name: "KOYO_CHAT", value: spec.threadId }],
  }];
}
