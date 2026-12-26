import { basename, dirname, join, resolve } from "node:path";
import { existsSync, readFileSync } from "node:fs";
export function workspace(cwd) {
  const start = resolve(cwd);
  let root = start;
  while (
    ![".git", "Cargo.toml", "package.json", "pyproject.toml", "go.mod"].some(
      (name) => existsSync(join(root, name)),
    )
  ) {
    if (root === dirname(root)) {
      root = start;
      break;
    }
    root = dirname(root);
  }
  let branch;
  try {
    let git = join(root, ".git");
    if (!existsSync(join(git, "HEAD")))
      git = resolve(
        root,
        readFileSync(git, "utf8")
          .trim()
          .replace(/^gitdir: /, ""),
      );
    branch = readFileSync(join(git, "HEAD"), "utf8").match(
      /^ref: refs\/heads\/(.+)/,
    )?.[1];
  } catch {}
  return { project: basename(root) || undefined, branch };
}

export function agent(provider, phase, cwd, model) {
  const app = {
    claude: "Claude Code",
    omp: "Oh My Pi",
    t3: "T3 Code",
    codex: "Codex",
    opencode: "OpenCode",
    aider: "Aider",
  }[provider];
  if (!app) throw Error("Unknown agent");
  const source_id = "hook:" + provider;
  if (phase === "stop") return { source_id, stop: true };
  return {
    source_id,
    provider,
    category: "ai_agent",
    app,
    phase,
    model: typeof model === "string" ? model.slice(0, 80) : undefined,
    ...workspace(cwd),
    ttl_secs: 60,
  };
}
export async function push(kind, event) {
  try {
    await fetch("http://127.0.0.1:47621/v1/events/" + kind, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(event),
      signal: AbortSignal.timeout(800),
    });
  } catch {}
}
