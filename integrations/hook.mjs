import { agent, push, workspace } from "./lib.mjs";
import { basename, extname } from "node:path";
const [provider, phase, model] = process.argv.slice(2);
if (provider === "zed") {
  const file = process.env.ZED_FILE;
  await push("editor", {
    source_id: "bridge:zed",
    provider,
    category: "editor",
    app: "Zed",
    ...workspace(process.env.ZED_WORKTREE_ROOT || process.cwd()),
    filename:
      process.env.AIO_RPC_FILES === "1" && file ? basename(file) : undefined,
    language:
      process.env.ZED_LANGUAGE || (file && extname(file).slice(1)) || undefined,
    line: Number(process.env.ZED_ROW) || undefined,
    column: Number(process.env.ZED_COLUMN) || undefined,
    diagnostics: Number(process.env.ZED_DIAGNOSTICS) || undefined,
  });
} else if (phase) {
  await push("agent", agent(provider, phase, process.cwd(), model));
} else {
  let raw = "";
  for await (const chunk of process.stdin) {
    raw += chunk;
    if (raw.length > 2000000) process.exit(0);
  }
  try {
    const input = JSON.parse(raw);
    const name = input.hook_event_name || input.type;
    const stages = {
      UserPromptSubmit: "thinking",
      PreToolUse: "running_tools",
      PostToolUse: "thinking",
      Stop: "waiting",
      SessionEnd: "stop",
      "turn.started": "thinking",
      "turn.completed": "waiting",
      "thread.closed": "stop",
      "tool.started": "running_tools",
    };
    let stage = stages[name];
    if (
      name === "PreToolUse" &&
      ["Edit", "Write", "MultiEdit"].includes(input.tool_name)
    )
      stage = "editing";
    if (stage)
      await push(
        "agent",
        agent(provider, stage, input.cwd || process.cwd(), input.model),
      );
  } catch {}
}
