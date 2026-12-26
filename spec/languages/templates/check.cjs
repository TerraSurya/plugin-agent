// Parse TypeScript and the resulting module without linking imports or running user code.
const { readFileSync } = require("node:fs");
const { stripTypeScriptTypes } = require("node:module");
const { SourceTextModule } = require("node:vm");

const source = readFileSync("main.mts", "utf8");
new SourceTextModule(stripTypeScriptTypes(source));
