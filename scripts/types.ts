import { compile } from "json-schema-to-typescript";
const command = Bun.spawn(
  [
    "cargo",
    "run",
    "-q",
    "--locked",
    "--offline",
    "-p",
    "aio-rpc",
    "--",
    "--schema",
  ],
  { stdout: "pipe", stderr: "inherit" },
);
const data = await new Response(command.stdout).text();
if (await command.exited) throw Error("Schema export failed");
const schemas = JSON.parse(data);
for (const key of ["event", "config"]) {
  const ts = await compile(schemas[key], key, {
    bannerComment: "// Generated from Rust by bun scripts/types.ts",
    additionalProperties: false,
  });
  await Bun.write("shared/" + key + ".ts", ts);
}
