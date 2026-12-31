# MESH for Visual Studio Code

Colours, mistakes as you type, hover help, completion, go to definition, renaming, and an "Ask"
button above every question.

1. Install the `mesh` command: `cargo install --path crates/mesh-cli` in the
   [repository](https://github.com/harsh11067/mesh-lang).
2. In this folder: `npm install`, then `npx vsce package`.
3. `code --install-extension mesh-lang-0.6.0.vsix`

If `mesh` isn't on your PATH, set `mesh.path` in the settings.

Other editors: start `mesh lsp` for files ending in `.mesh`. In Neovim:

```lua
vim.filetype.add({ extension = { mesh = "mesh" } })
vim.api.nvim_create_autocmd("FileType", { pattern = "mesh", callback = function()
  vim.lsp.start({ name = "mesh", cmd = { "mesh", "lsp" } })
end })
```
