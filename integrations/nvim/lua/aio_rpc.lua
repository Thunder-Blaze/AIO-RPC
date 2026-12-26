local M = {}
function M.setup(opts)
  opts = opts or {}
  local id = 'nvim:' .. vim.fn.getpid()
  local function send(payload)
    vim.system({'curl','-s','--max-time','1','-H','Content-Type: application/json',
      '--data-binary','@-','http://127.0.0.1:47621/v1/events/editor'}, {stdin=vim.json.encode(payload)})
  end
  local function stop() send({source_id=id,stop=true}) end
  local focused=true
  local function refresh()
    if not focused or vim.bo.buftype ~= '' then return end
    local root=vim.fs.root(0,{'.git','go.mod','Cargo.toml','pyproject.toml','package.json'}) or vim.fn.getcwd()
    local cursor=vim.api.nvim_win_get_cursor(0)
    local head=io.open(root..'/.git/HEAD','r')
    local branch
    if head then branch=(head:read('*l') or ''):match('^ref: refs/heads/(.+)') head:close() end
    local name=vim.fn.expand('%:t')
    send({source_id=id,provider='nvim',app='Neovim',category='editor',project=vim.fs.basename(root),
      branch=branch,language=vim.bo.filetype~='' and vim.bo.filetype or nil,
      filename=opts.filenames and name~='' and name or nil,line=cursor[1],column=cursor[2]+1,
      diagnostics=#vim.diagnostic.get(0)})
  end
  local group=vim.api.nvim_create_augroup('AioRpc',{clear=true})
  if M.timer then M.timer:close() end
  M.timer=vim.uv.new_timer()
  M.timer:start(0,15000,vim.schedule_wrap(refresh))
  vim.api.nvim_create_autocmd({'BufEnter','BufWritePost'},{group=group,callback=refresh})
  vim.api.nvim_create_autocmd('FocusGained',{group=group,callback=function() focused=true refresh() end})
  vim.api.nvim_create_autocmd({'FocusLost','VimLeavePre'},{group=group,callback=function() focused=false stop() end})
end
return M
