import { create } from "@bufbuild/protobuf";

import * as pb from "../../gen/koyo/chat/v1/records_pb";
import { HostError } from "../../protocol/errors";
import { MessageId, RequestId, RunId, ThreadId } from "../../protocol/ids";
import type { Answer, Request, RequestPayload, Response } from "../../protocol/model";
import { DECISION, PLAN_DECISION, REQUEST_STATUS, TOOL_FAMILY } from "./enums";
import { given, id, json, orNone, orNull, readJson } from "./values";

/** What a request asks, as the wire has it. */
function wirePayload(payload: RequestPayload): pb.Request["payload"] {
  switch (payload.kind) {
    case "approval": {
      return {
        case: "approval",
        value: create(pb.ApprovalSchema, {
          tool: payload.tool,
          family: TOOL_FAMILY.wire(payload.family),
          title: payload.title,
          label: payload.label,
          detail: payload.detail,
          change: payload.change === null ? undefined : { lines: payload.change },
          input: json(payload.input),
          reason: orNone(payload.reason),
          allowSession: orNone(payload.allowSession),
        }),
      };
    }
    case "question": {
      return {
        case: "question",
        value: create(pb.QuestionsSchema, {
          questions: payload.questions.map((question) => ({
            id: question.id,
            header: question.header,
            question: question.question,
            multiSelect: question.multiSelect,
            options: question.options.map((option) => ({
              label: option.label,
              description: orNone(option.description),
              preview: orNone(option.preview),
            })),
          })),
          live: payload.live,
        }),
      };
    }
    case "plan": {
      return { case: "plan", value: create(pb.ProposedPlanSchema, { markdown: payload.markdown }) };
    }
  }
}

/** What a request the wire carries asks. */
function readPayload(payload: pb.Request["payload"]): RequestPayload {
  switch (payload.case) {
    case "approval": {
      const { value } = payload;
      return {
        kind: "approval",
        tool: value.tool,
        family: TOOL_FAMILY.read(value.family, "A tool's family"),
        title: value.title,
        label: value.label,
        detail: value.detail,
        change: value.change?.lines ?? null,
        input: readJson(value.input),
        reason: orNull(value.reason),
        allowSession: value.allowSession === undefined
          ? null
          : { label: value.allowSession.label },
      };
    }
    case "question": {
      const { value } = payload;
      return {
        kind: "question",
        questions: value.questions.map((question) => ({
          id: question.id,
          header: question.header,
          question: question.question,
          multiSelect: question.multiSelect,
          options: question.options.map((option) => ({
            label: option.label,
            description: orNull(option.description),
            preview: orNull(option.preview),
          })),
        })),
        live: value.live,
      };
    }
    case "plan": {
      return { kind: "plan", markdown: payload.value.markdown };
    }
    case undefined: {
      throw new HostError("bad_request", "A request is of a kind this host doesn't know.");
    }
  }
}

/** A person's answer to a request, as the wire has it. */
export function wireResponse(response: Response): pb.Response {
  switch (response.kind) {
    case "approval": {
      const { decision, message } = response;
      return create(pb.ResponseSchema, {
        kind: {
          case: "approval",
          value: { decision: DECISION.wire(decision), message: orNone(message) },
        },
      });
    }
    case "question": {
      const answers = Object.fromEntries(Object.entries(response.answers)
        .map(([question, choices]) => [question, { choices }]));
      return create(pb.ResponseSchema, { kind: { case: "question", value: { answers } } });
    }
    case "plan": {
      const decision = PLAN_DECISION.wire(response.decision);
      return create(pb.ResponseSchema, { kind: { case: "plan", value: { decision } } });
    }
  }
}

/** A person's answer to a request, as the wire carries it. */
export function readResponse(wire: pb.Response | undefined): Response {
  const { kind } = given(wire, "An answer");
  switch (kind.case) {
    case "approval": {
      const { decision, message } = kind.value;
      return {
        kind: "approval",
        decision: DECISION.read(decision, "A decision"),
        message: orNull(message),
      };
    }
    case "question": {
      const answers = Object.fromEntries(Object.entries(kind.value.answers)
        .map(([question, { choices }]) => [question, choices]));
      return { kind: "question", answers };
    }
    case "plan": {
      return { kind: "plan", decision: PLAN_DECISION.read(kind.value.decision, "A decision") };
    }
    case undefined: {
      throw new HostError("bad_request", "An answer is of a kind this host doesn't know.");
    }
  }
}

function wireAnswer(answer: Answer): pb.Answer {
  return create(pb.AnswerSchema, {
    kind: answer.kind === "message"
      ? { case: "messageId", value: answer.messageId }
      : { case: "response", value: wireResponse(answer) },
  });
}

function readAnswer(wire: pb.Answer): Answer {
  const { kind } = wire;
  return kind.case === "messageId"
    ? { kind: "message", messageId: id(MessageId, kind.value, "A message") }
    : readResponse(kind.value);
}

export function wireRequest(request: Request): pb.Request {
  return create(pb.RequestSchema, {
    id: request.id,
    threadId: request.threadId,
    runId: request.runId,
    status: REQUEST_STATUS.wire(request.status),
    payload: wirePayload(request.payload),
    answer: request.answer === null ? undefined : wireAnswer(request.answer),
    createdAt: request.createdAt,
    resolvedAt: orNone(request.resolvedAt),
    seq: BigInt(request.seq),
  });
}

export function readRequest(wire: pb.Request): Request {
  return {
    id: id(RequestId, wire.id, "A request"),
    threadId: id(ThreadId, wire.threadId, "A request's chat"),
    runId: id(RunId, wire.runId, "A request's turn"),
    status: REQUEST_STATUS.read(wire.status, "A request's status"),
    payload: readPayload(wire.payload),
    answer: wire.answer === undefined ? null : readAnswer(wire.answer),
    createdAt: wire.createdAt,
    resolvedAt: orNull(wire.resolvedAt),
    seq: Number(wire.seq),
  };
}
