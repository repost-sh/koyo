import type { SDKUserMessage } from "@anthropic-ai/claude-agent-sdk";

import type { TurnInput } from "../provider";
import { preparePrompt } from "../shared/prompts";

/** A block of a prompt's content. */
type Block = Exclude<SDKUserMessage["message"]["content"], string>[number];

/**
 * `turn` as the CLI takes it: its text after its pictures, the other files named below it,
 * with its id as the message's uuid and, for a message joining a running turn, the priority
 * that lands it at the turn's next step (4.5.2).
 */
export async function userMessage(turn: TurnInput, priority?: "next"): Promise<SDKUserMessage> {
  const prepared = await preparePrompt(turn, true);
  const images: Block[] = prepared.images.map(({ mime, data }) => ({
    type: "image",
    source: { type: "base64", media_type: mime, data },
  }));
  const words: Block[] = prepared.text === "" ? [] : [{ type: "text", text: prepared.text }];
  const content: Block[] = [...images, ...words];
  return {
    type: "user",
    message: { role: "user", content },
    parent_tool_use_id: null,
    uuid: turn.promptId,
    ...(priority === undefined ? {} : { priority }),
  };
}
