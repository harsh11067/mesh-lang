# MESH for Visual Studio Code

Colours, mistakes as you type, hover help, completion, go to definition, renaming, and an "Ask"
button above every question.

1. Get the `mesh` command and `mesh-lang-0.8.0.vsix` from the
   [releases](https://github.com/harsh11067/mesh-lang/releases).
2. `code --install-extension mesh-lang-0.8.0.vsix`

If `mesh` isn't on your PATH, set `mesh.path` in the settings. To build the extension yourself, run
`npm install` and `npx vsce package` in this folder. `npm test` starts a separate copy of Visual
Studio Code and tries everything above in it.

Other editors: start `mesh lsp` for files ending in `.mesh`. In Neovim:

```lua
vim.filetype.add({ extension = { mesh = "mesh" } })
vim.api.nvim_create_autocmd("FileType", { pattern = "mesh", callback = function()
  vim.lsp.start({ name = "mesh", cmd = { "mesh", "lsp" } })
end })
```
