import type { ExtensionAPI } from "@oh-my-pi/pi-coding-agent";
import { agent, push } from "./lib.mjs";
export default function presence(pi: ExtensionAPI) {
  let refresh: ReturnType<typeof setInterval> | undefined;
  const emit = (
    phase: string,
    ctx: { cwd: string; model?: { id: string } },
  ) => {
    clearInterval(refresh);
    const send = () =>
      void push("agent", agent("omp", phase, ctx.cwd, ctx.model?.id));
    send();
    if (!["waiting", "stop"].includes(phase))
      refresh = setInterval(send, 20000);
  };
  pi.on("agent_start", (_, ctx) => emit("thinking", ctx));
  pi.on("tool_call", (e, ctx) =>
    emit(
      ["write", "edit"].includes(e.toolName) ? "editing" : "running_tools",
      ctx,
    ),
  );
  pi.on("turn_start", (_, ctx) => emit("thinking", ctx));
  pi.on("agent_end", (_, ctx) => emit("waiting", ctx));
  pi.on("session_shutdown", (_, ctx) => emit("stop", ctx));
}
