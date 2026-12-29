import { test, expect } from '@playwright/test';

test.beforeEach(async ({ page }) => {
  await page.route('http://127.0.0.1:1420/', route => route.fulfill({ contentType: 'text/html; charset=utf-8', body: `
    <html><head><meta charset="UTF-8"></head><body><div id="root"></div><script type="module">
    import RefreshRuntime from '/@react-refresh';
    RefreshRuntime.injectIntoGlobalHook(window);
    window.$RefreshReg$ = () => {};
    window.$RefreshSig$ = () => (type) => type;
    window.__vite_plugin_react_preamble_installed__ = true;
    import { mockIPC } from '/node_modules/@tauri-apps/api/mocks.js';
    import { emit } from '/node_modules/@tauri-apps/api/event.js';
    window.calls = [];
    let inventory = [{id:'server-1',name:'开发服务器',host:'10.0.0.10',port:22,username:'dev',auth_type:'password',jump_server_id:''}];
    window.hostKey = () => emit('host-key', {id:'key-1',host:'10.0.0.10',port:22,role:'target',algorithm:'Ed25519',fingerprint:'SHA256:test-fingerprint',previous_fingerprint:null});
    mockIPC(async (command,args) => {
      window.calls.push({command,args:JSON.parse(JSON.stringify(args ?? {}))});
      if(command === 'servers') return inventory;
      if(command === 'ai_config') return {endpoint:'https://model.example.test/v1',model:'test-model',has_key:true};
      if(command === 'ai_chat') { const fence=String.fromCharCode(96).repeat(3); const result='建议命令：\\n'+fence+'execute\\nwhoami\\n'+fence; args.output.onmessage(result); return result; }
      if(command === 'request') {
        if(args.action === 'database.list') return [{id:'db-1',name:'测试数据库',engine:'mysql',host:'localhost',port:3306,username:'test',database_name:'test'}];
        if(args.action === 'database.history') return [];
        if(args.action === 'database.query') return {columns:['value'],rows:[['中文结果']],affected_rows:0,elapsed_ms:2,message:'OK'};
        if(args.action === 'sftp.read') return 'original file content';
        if(args.action === 'exec') return 'test-user';
      }
      if(command === 'add_server') { inventory.push({...args.input,id:'server-2'}); return 'server-2'; }
      if(command === 'connect') {
        args.output.onmessage({kind:'data',bytes:Array.from(new TextEncoder().encode('Welcome to Orbit\\r\\n中文终端已就绪\\r\\n$ '))});
        return args.token;
      }
      if(command === 'files') return [{name:'projects',path:'/home/dev/projects',is_dir:true,size:0,permissions:'755'}];
      return null;
    }, {shouldMockEvents:true});
    await import('/src/main.tsx');
    </script></body></html>` }));
  await page.goto('/');
});

test('connection lifecycle keeps inactive sessions and releases closed tabs', async ({ page }) => {
  await page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' }).click();
  await expect(page.getByText('已连接', { exact: true })).toBeVisible();
  await expect.poll(() => page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'acknowledge').length)).toBeGreaterThan(0);
  await page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' }).click();
  await expect(page.getByRole('tab')).toHaveCount(2);
  await page.getByRole('tab').first().click();
  expect(await page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'connect').length)).toBe(2);
  await page.getByRole('button', { name: '关闭 开发服务器' }).first().click();
  await page.getByRole('dialog', { name: '关闭终端确认' }).getByRole('button', { name: '关闭终端', exact: true }).click();
  await expect(page.getByRole('tab')).toHaveCount(1);
  await expect.poll(() => page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'disconnect').length)).toBe(1);
  await page.screenshot({ path: '/tmp/orbit-windows-terminal.png' });
});

test('server creation persists through the backend and exposes validation', async ({ page }) => {
  await page.getByLabel('新增', { exact: true }).click();
  await page.locator('.new-menu').getByRole('button', { name: '添加服务器', exact: true }).click();
  await page.getByLabel('名称', { exact: true }).fill('测试主机');
  await page.getByLabel('主机地址').fill('10.0.0.20');
  await page.getByLabel('用户名', { exact: true }).fill('test');
  await page.getByLabel('密码', { exact: true }).fill('test-only');
  await page.getByRole('button', { name: '保存服务器' }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.getByRole('button', { name: '测试主机 test@10.0.0.20' })).toBeVisible();
});

test('host trust requires explicit action and file panel lists remote data', async ({ page }) => {
  await page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' }).click();
  await page.evaluate(() => (window as any).hostKey());
  await expect(page.getByRole('dialog')).toContainText('SHA256:test-fingerprint');
  expect(await page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'resolve_host_key').length)).toBe(0);
  await page.getByRole('button', { name: '拒绝', exact: true }).click();
  const call = await page.evaluate(() => (window as any).calls.find((call: any) => call.command === 'resolve_host_key'));
  expect(call.args.trust).toBe(false);
  await page.getByRole('button', { name: '文件', exact: true }).click();
  await expect(page.getByRole('button', { name: '▸ projects 目录' })).toBeVisible();
});

test('directory loading cannot overwrite a path being edited', async ({ page }) => {
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__;
    const original = internals.invoke;
    internals.invoke = (command: string, args: unknown, options: unknown) => command === 'files'
      ? new Promise(resolve => { (window as any).releaseFiles = () => { internals.invoke = original; resolve(original(command, args, options)); }; })
      : original(command, args, options);
  });
  await page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' }).click();
  await page.getByRole('button', { name: '文件', exact: true }).click();
  await expect(page.getByLabel('远程目录')).toBeDisabled();
  await page.evaluate(() => (window as any).releaseFiles());
  await expect(page.getByLabel('远程目录')).toBeEnabled();
  await page.getByLabel('远程目录').fill('/projects');
  await page.getByRole('button', { name: '前往', exact: true }).click();
  await expect.poll(() => page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'files').at(-1).args.path)).toBe('/projects');
});

test('local terminal, split panes, search and settings preserve live sessions', async ({ page }) => {
  await page.getByRole('button', { name: '本地终端', exact: true }).click();
  await expect(page.getByRole('tab', { name: 'PowerShell' })).toBeVisible();
  const call = await page.evaluate(() => (window as any).calls.find((call: any) => call.command === 'connect'));
  expect(call.args.serverId).toBe('__local__');
  await page.getByLabel('工作区操作').click();
  await page.getByRole('button', { name: '左右分屏' }).click();
  await page.getByLabel('工作区操作').click();
  await expect(page.locator('.terminal-pane.active')).toHaveCount(2);
  await page.getByRole('separator', { name: '调整分屏' }).press('ArrowRight');
  await expect(page.getByRole('separator', { name: '调整分屏' })).toHaveAttribute('aria-valuenow', '55');
  await page.getByRole('button', { name: '搜索', exact: true }).first().click();
  await page.getByLabel('搜索终端文本').fill('Orbit');
  await page.getByRole('button', { name: '设置', exact: true }).click();
  await page.getByLabel('终端主题').selectOption('nord');
  await page.getByRole('button', { name: '保存设置' }).click();
  expect(await page.evaluate(() => JSON.parse(localStorage.getItem('orbit-settings')!).theme)).toBe('nord');
  expect(await page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'connect').length)).toBe(2);
  await page.getByRole('button', { name: '合并视图' }).click();
  await expect(page.locator('.terminal-pane.active')).toHaveCount(1);
});

test('server editing sends null secrets so stored credentials are retained', async ({ page }) => {
  await page.getByRole('button', { name: '资产与凭据管理' }).click();
  await page.getByLabel('选择主机 开发服务器').check();
  await page.getByRole('button', { name: '编辑连接' }).click();
  await page.getByLabel('名称', { exact: true }).fill('改名服务器');
  await page.getByRole('button', { name: '保存服务器' }).click();
  const call = await page.evaluate(() => (window as any).calls.find((call: any) => call.command === 'request' && call.args.action === 'server.update'));
  expect(call.args.args.input.password).toBeNull();
  expect(call.args.args.input.name).toBe('改名服务器');
});

test('temporary connections do not persist assets before explicit save', async ({ page }) => {
  await page.getByLabel('新增', { exact: true }).click();
  await page.getByRole('button', { name: '临时连接', exact: true }).click();
  await page.getByLabel('名称', { exact: true }).fill('临时主机');
  await page.getByLabel('主机地址').fill('10.0.0.30');
  await page.getByLabel('用户名', { exact: true }).fill('tester');
  await page.getByLabel('密码', { exact: true }).fill('temporary-test');
  await page.getByRole('dialog').getByRole('button', { name: '临时连接', exact: true }).click();
  await expect(page.getByRole('tab', { name: '临时主机' })).toBeVisible();
  const calls = await page.evaluate(() => (window as any).calls);
  expect(calls.some((call: any) => call.command === 'add_server')).toBe(false);
  expect(calls.find((call: any) => call.command === 'connect').args.temporary.password).toBe('temporary-test');
  await page.getByRole('button', { name: '关闭 临时主机' }).click();
  await page.getByRole('dialog', { name: '关闭终端确认' }).getByRole('button', { name: '关闭终端', exact: true }).click();
  await expect(page.getByRole('tab')).toHaveCount(0);
});

test('database writes require confirmation while read-only queries return rows', async ({ page }) => {
  await page.getByRole('button', { name: '管理数据库', exact: true }).click();
  await page.locator('.database-panel:visible').getByLabel('数据库连接', { exact: true }).selectOption('db-1');
  await page.locator('.database-panel:visible').getByLabel('SQL', { exact: true }).fill('SELECT 1');
  await page.getByRole('button', { name: '执行 SQL' }).click();
  await expect(page.getByRole('cell', { name: '中文结果' })).toBeVisible();
  let calls = await page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'request' && call.args.action === 'database.query'));
  expect(calls[0].args.args.input.read_only).toBe(true);
  await page.locator('.database-panel:visible').getByLabel('只读模式').uncheck();
  await page.locator('.database-panel:visible').getByLabel('SQL', { exact: true }).fill('DELETE FROM test');
  page.once('dialog', dialog => dialog.dismiss());
  await page.getByRole('button', { name: '执行 SQL' }).click();
  calls = await page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'request' && call.args.action === 'database.query'));
  expect(calls).toHaveLength(1);
  page.once('dialog', dialog => dialog.accept());
  await page.getByRole('button', { name: '执行 SQL' }).click();
  await expect.poll(() => page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'request' && call.args.action === 'database.query').length)).toBe(2);
});

test('AI suggestions cannot execute without server selection and confirmation', async ({ page }) => {
  await page.getByRole('button', { name: 'AI', exact: true }).click();
  await page.getByLabel('AI 服务器上下文').selectOption('server-1');
  await page.getByLabel('Agent 模式（执行前确认）').check();
  await page.getByLabel('AI 消息').fill('查询当前用户');
  await page.getByRole('button', { name: '发送', exact: true }).click();
  await expect(page.getByRole('button', { name: '确认执行并继续' })).toBeVisible();
  const executions = () => page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'request' && call.args.action === 'exec').length);
  expect(await executions()).toBe(0);
  page.once('dialog', dialog => dialog.dismiss());
  await page.getByRole('button', { name: '确认执行并继续' }).click();
  expect(await executions()).toBe(0);
  page.once('dialog', dialog => dialog.accept());
  await page.getByRole('button', { name: '确认执行并继续' }).click();
  await expect.poll(executions).toBe(1);
  await expect(page.getByRole('button', { name: '确认执行并继续' })).toBeVisible();
  expect(await executions()).toBe(1);
});


test('workspace matches native layout and quick connection retains sessions', async ({ page }) => {
  const toolbar = await page.locator('.global-toolbar').boundingBox();
  const sidebar = await page.locator('.sidebar').boundingBox();
  const dock = await page.getByLabel('会话工具').boundingBox();
  expect(toolbar?.height).toBe(40);
  expect(sidebar?.width).toBe(245);
  expect(sidebar?.y).toBe(40);
  expect(dock?.width).toBe(52);
  expect(dock?.x).toBe(1228);
  await expect(page.locator('.tabbar').getByRole('button', { name: '数据库' })).toHaveCount(0);
  await page.getByLabel('快速连接').fill('开发');
  await page.locator('.quick-results').getByRole('button', { name: /开发服务器/ }).click();
  await expect(page.getByRole('tab', { name: '开发服务器' })).toBeVisible();
  await page.getByRole('button', { name: '文件', exact: true }).click();
  await expect(page.getByRole('button', { name: '关闭文件面板' })).toBeVisible();
  await page.getByRole('button', { name: '关闭文件面板' }).click();
  expect(await page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'connect').length)).toBe(1);
});

test('asset sidebar can be resized and persists width', async ({ page }) => {
  const handle = await page.getByRole('separator', { name: '调整资产栏宽度' }).boundingBox();
  await page.mouse.move(handle!.x + handle!.width / 2, handle!.y + 200);
  await page.mouse.down();
  await page.mouse.move(handle!.x + handle!.width / 2 + 100, handle!.y + 200, { steps: 5 });
  await page.mouse.up();
  const sidebar = await page.locator('.sidebar').boundingBox();
  const brand = await page.locator('.topbar-brand').boundingBox();
  expect(Math.abs(sidebar!.width - 345)).toBeLessThanOrEqual(2);
  expect(brand!.width).toBe(sidebar!.width);
  expect(await page.evaluate(() => localStorage.getItem('orbit-sidebar-width'))).toBe(String(Math.round(sidebar!.width)));
});


test('quick address entry opens temporary connection and settings use native categories', async ({ page }) => {
  await page.getByLabel('快速连接').fill('dev@example.test:2222');
  await page.getByLabel('快速连接').press('Enter');
  await expect(page.getByLabel('主机地址')).toHaveValue('example.test');
  await expect(page.getByLabel('端口', { exact: true })).toHaveValue('2222');
  await expect(page.getByLabel('用户名', { exact: true })).toHaveValue('dev');
  await page.getByRole('button', { name: '取消', exact: true }).click();
  await page.getByRole('button', { name: '设置', exact: true }).click();
  await expect(page.getByRole('button', { name: '选择主题 nord', exact: true })).toBeVisible();
  await page.getByRole('button', { name: '终端', exact: true }).click();
  await expect(page.getByLabel('终端字体')).toBeVisible();
  await expect(page.getByLabel('终端主题')).not.toBeVisible();
  await page.getByRole('button', { name: '连接', exact: true }).click();
  await expect(page.getByLabel('连接超时（秒）')).toBeVisible();
  await page.getByRole('button', { name: '关闭', exact: true }).click();
  await page.screenshot({ path: '/tmp/orbit-windows-home-aligned.png' });
});

test('nested split layout belongs to its tab and closes only the focused pane', async ({ page }) => {
  await page.getByRole('button', { name: '本地终端', exact: true }).click();
  await page.keyboard.press('Control+Shift+D');
  await page.keyboard.press('Control+Alt+D');
  await expect(page.locator('.terminal-pane.active')).toHaveCount(3);
  await expect(page.getByRole('tab')).toHaveCount(1);
  await expect(page.getByRole('separator', { name: '调整分屏' })).toHaveCount(2);
  await page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' }).click();
  await expect(page.locator('.terminal-pane.active')).toHaveCount(1);
  await page.getByRole('tab', { name: 'PowerShell' }).click();
  await expect(page.locator('.terminal-pane.active')).toHaveCount(3);
  expect(await page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'connect').length)).toBe(4);
  await page.keyboard.press('Control+Shift+W');
  await expect(page.locator('.terminal-pane.active')).toHaveCount(2);
  await expect.poll(() => page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'disconnect').length)).toBe(1);
});

test('AI sessions survive closing the drawer and stay separate between terminal tabs', async ({ page }) => {
  await page.getByRole('button', { name: '本地终端', exact: true }).click();
  await page.getByRole('button', { name: 'AI', exact: true }).click();
  await page.getByLabel('AI 消息').fill('保留这条对话');
  await page.getByRole('button', { name: '发送', exact: true }).click();
  await expect(page.locator('.chat-message.user')).toContainText('保留这条对话');
  await page.getByRole('button', { name: '关闭', exact: true }).click();
  await page.getByRole('button', { name: 'AI', exact: true }).click();
  await expect(page.locator('.chat-message.user')).toContainText('保留这条对话');
  await page.getByRole('button', { name: '新对话', exact: true }).click();
  await expect(page.locator('.chat-message')).toHaveCount(0);
  await page.getByLabel('AI 会话').selectOption({ label: '保留这条对话' });
  await expect(page.locator('.chat-message.user')).toContainText('保留这条对话');
  await page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' }).click();
  await page.getByRole('button', { name: 'AI', exact: true }).click();
  await expect(page.locator('.ai-panel:visible .chat-message')).toHaveCount(0);
  await page.getByRole('tab', { name: 'PowerShell' }).click();
  await expect(page.locator('.ai-panel:visible .chat-message.user')).toContainText('保留这条对话');
});

test('database query and results survive returning to the terminal', async ({ page }) => {
  await page.getByRole('button', { name: '管理数据库', exact: true }).click();
  await page.locator('.database-panel:visible').getByLabel('数据库连接', { exact: true }).selectOption('db-1');
  await page.locator('.database-panel:visible').getByLabel('SQL', { exact: true }).fill('SELECT 1');
  await page.getByRole('button', { name: '执行 SQL' }).click();
  await expect(page.getByRole('cell', { name: '中文结果' })).toBeVisible();
  const call = await page.evaluate(() => (window as any).calls.find((call: any) => call.command === 'request' && call.args.action === 'database.query'));
  expect(call.args.args.input.sql).toBe('SELECT 1\nLIMIT 200');
  await page.getByRole('button', { name: '返回终端', exact: true }).click();
  await page.getByRole('tab', { name: '测试数据库', exact: true }).click();
  await expect(page.locator('.database-panel:visible').getByLabel('SQL', { exact: true })).toHaveValue('SELECT 1');
  await expect(page.getByRole('cell', { name: '中文结果' })).toBeVisible();
  await page.screenshot({ path: '/tmp/orbit-windows-database-aligned.png' });
});

test('auto limit preserves quoted tokens, nested selects and write statement boundaries', async ({ page }) => {
  const values = await page.evaluate(async () => {
    const { autoLimit } = await import('/src/queryPolicy.ts' as string);
    return [
      autoLimit("SELECT 'limit', (SELECT 1 LIMIT 1)", 20, true),
      autoLimit('SELECT * FROM t LIMIT 5', 20, true),
      autoLimit('SELECT * FROM t FOR UPDATE', 20, true),
      autoLimit('SELECT 1; DELETE FROM t', 20, true),
      autoLimit('SELECT 1 -- limit', 20, true),
      autoLimit('SELECT 1; -- note', 20, true),
      autoLimit('SELECT $$limit;$$', 20, true),
      autoLimit('SELECT 1', 20, false),
    ];
  });
  expect(values).toEqual(["SELECT 'limit', (SELECT 1 LIMIT 1)\nLIMIT 20", 'SELECT * FROM t LIMIT 5', 'SELECT * FROM t FOR UPDATE', 'SELECT 1; DELETE FROM t', 'SELECT 1 -- limit\nLIMIT 20', 'SELECT 1\nLIMIT 20', 'SELECT $$limit;$$\nLIMIT 20', 'SELECT 1']);
});

test('batch cancellation stops active jobs and never starts queued hosts', async ({ page }) => {
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__, original = internals.invoke;
    let cancelled = false;
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'command_start') { (window as any).batchStarted = ((window as any).batchStarted || 0) + 1; return 'job-1'; }
      if (command === 'command_cancel') { cancelled = true; return; }
      if (command === 'command_poll') return { status: { status: cancelled ? 'cancelled' : 'running', exitCode: null }, output: { chunk: '', nextCursor: 0 } };
      if (command === 'command_release') { (window as any).batchReleased = true; return; }
      return original(command, args, options);
    };
  });
  await page.getByLabel('新增', { exact: true }).click();
  await page.locator('.new-menu').getByRole('button', { name: '添加服务器', exact: true }).click();
  await page.getByLabel('名称', { exact: true }).fill('第二台');
  await page.getByLabel('主机地址').fill('10.0.0.20');
  await page.getByLabel('用户名', { exact: true }).fill('test');
  await page.getByLabel('密码', { exact: true }).fill('test-only');
  await page.getByRole('button', { name: '保存服务器' }).click();
  await page.getByLabel('工作区操作').click();
  await page.getByRole('button', { name: '批量执行', exact: true }).click();
  await page.getByLabel('工作区操作').click();
  await page.getByRole('button', { name: '全选', exact: true }).click();
  await page.getByLabel('最大并发').fill('1');
  await page.getByLabel('批量命令').fill('sleep 10');
  page.once('dialog', dialog => dialog.accept());
  await page.getByRole('button', { name: '确认并执行' }).click();
  await expect.poll(() => page.evaluate(() => (window as any).batchStarted)).toBe(1);
  await page.getByRole('button', { name: '取消执行' }).click();
  await expect(page.getByRole('heading', { name: '第二台 · 已取消' })).toBeVisible();
  expect(await page.evaluate(() => (window as any).batchStarted)).toBe(1);
  expect(await page.evaluate(() => (window as any).batchReleased)).toBe(true);
});

test('SFTP uploads queue multiple files and continue when the drawer is hidden', async ({ page }) => {
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__, original = internals.invoke;
    let count = 0;
    (window as any).transfers = [];
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'plugin:dialog|open') return ['C:\\fixtures\\first.txt', 'C:\\fixtures\\second.txt'];
      if (command === 'reserve_transfer') return `transfer-${++count}`;
      if (command === 'transfer') return new Promise(resolve => { (window as any).transfers.push(args.request); (window as any).finishTransfer = () => resolve(null); });
      return original(command, args, options);
    };
  });
  await page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' }).click();
  await page.getByRole('button', { name: '文件', exact: true }).click();
  await page.getByRole('button', { name: '上传文件', exact: true }).click();
  await expect.poll(() => page.evaluate(() => (window as any).transfers.length)).toBe(1);
  await expect(page.locator('.transfer-queue')).toContainText('second.txt');
  await page.getByRole('button', { name: '关闭文件面板' }).click();
  await page.evaluate(() => (window as any).finishTransfer());
  await expect.poll(() => page.evaluate(() => (window as any).transfers.length)).toBe(2);
  await page.evaluate(() => (window as any).finishTransfer());
  await page.getByRole('button', { name: '文件', exact: true }).click();
  await expect(page.locator('.transfer-queue summary')).toHaveText('传输队列 · 2/2');
  expect(await page.evaluate(() => (window as any).transfers.map((item: any) => item.remote_path))).toEqual(['./first.txt', './second.txt']);
});

test('database tabs retain independent SQL without rerunning queries', async ({ page }) => {
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__, original = internals.invoke;
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'request' && args.action === 'database.list') return [{ id: 'db-1', name: '第一库', engine: 'mysql', database_name: 'first' }, { id: 'db-2', name: '第二库', engine: 'postgres' }];
      return original(command, args, options);
    };
  });
  await page.getByRole('button', { name: '管理数据库', exact: true }).click();
  await page.locator('.database-panel:visible').getByLabel('数据库连接', { exact: true }).selectOption('db-1');
  await page.locator('.database-panel:visible').getByLabel('SQL', { exact: true }).fill('SELECT 111');
  await page.getByRole('button', { name: '执行 SQL' }).click();
  await expect(page.getByRole('cell', { name: '中文结果' })).toBeVisible();
  await page.locator('.database-panel:visible').getByLabel('数据库连接', { exact: true }).selectOption('db-2');
  await expect(page.getByRole('tab')).toHaveCount(2);
  await expect(page.locator('.database-panel:visible').getByLabel('SQL', { exact: true })).toHaveValue('');
  await page.locator('.database-panel:visible').getByLabel('SQL', { exact: true }).fill('SELECT 222');
  await page.getByRole('tab', { name: '第一库' }).click();
  await expect(page.locator('.database-panel:visible').getByLabel('SQL', { exact: true })).toHaveValue('SELECT 111');
  await expect(page.getByRole('cell', { name: '中文结果' })).toBeVisible();
  await page.getByRole('tab', { name: '第二库' }).click();
  await expect(page.locator('.database-panel:visible').getByLabel('SQL', { exact: true })).toHaveValue('SELECT 222');
  expect(await page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'request' && call.args.action === 'database.query').length)).toBe(1);
});

test('custom shortcuts are saved and control the workspace', async ({ page }) => {
  await page.getByRole('button', { name: '设置', exact: true }).click();
  await page.getByRole('button', { name: '快捷键', exact: true }).click();
  await page.getByLabel('本地终端快捷键').press('Control+Alt+N');
  await page.getByRole('button', { name: '保存设置' }).click();
  await page.keyboard.press('Control+Alt+N');
  await expect(page.getByRole('tab', { name: 'PowerShell' })).toBeVisible();
});


test('MySQL instance switches databases and table clicks fetch 200 rows read-only', async ({ page }) => {
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__;
    const original = internals.invoke;
    internals.invoke = (command: string, args: any, options: unknown) => {
      if (command === 'request' && args.action === 'database.list') return [{ id: 'instance', name: 'MySQL 实例', engine: 'mysql', database_name: '' }];
      if (command === 'request' && args.action === 'database.catalogs') return ['first', 'second'];
      if (command === 'request' && ['database.schema', 'database.backup'].includes(args.action)) {
        (window as any).calls.push({command, args});
        return args.action === 'database.schema' ? { tables: [{ name: args.args.database_name + '_table', columns: [] }] } : { message: '备份完成', warnings: [] };
      }
      return original(command, args, options);
    };
  });
  await page.getByRole('button', { name: '管理数据库', exact: true }).click();
  let panel = page.locator('.database-panel:visible');
  await panel.getByLabel('数据库连接', { exact: true }).selectOption('instance');
  await expect(panel.getByRole('button', { name: '执行 SQL' })).toBeDisabled();
  await panel.getByLabel('当前数据库').selectOption('first');
  await panel.getByLabel('SQL', { exact: true }).fill('SELECT custom_draft');
  await panel.locator('summary').filter({ hasText: 'first_table' }).click();
  await expect(panel.getByText('中文结果', { exact: true })).toBeVisible();
  const query = await page.evaluate(() => (window as any).calls.filter((call: any) => call.args?.action === 'database.query').at(-1));
  expect(query.args.args.database_name).toBe('first');
  expect(query.args.args.input.sql).toBe('SELECT * FROM `first_table`\nLIMIT 200');
  expect(query.args.args.input.read_only).toBe(true);
  await panel.getByRole('button', { name: 'SQL 查询', exact: true }).click();
  await expect(panel.getByLabel('SQL', { exact: true })).toHaveValue('SELECT custom_draft');
  await panel.getByLabel('当前数据库').selectOption('second');
  await expect(panel.getByText('中文结果', { exact: true })).toHaveCount(0);
  await expect(panel.getByLabel('SQL', { exact: true })).toHaveValue('');
  await expect(panel.locator('summary').filter({ hasText: 'second_table' })).toBeVisible();
  await panel.getByRole('button', { name: '加载结构', exact: true }).click();
  await panel.getByRole('button', { name: '备份数据库', exact: true }).click();
  for (const action of ['database.schema', 'database.backup']) {
    const call = await page.evaluate(action => (window as any).calls.filter((call: any) => call.args?.action === action).at(-1), action);
    expect(call.args.args.database_name).toBe('second');
  }
  await panel.getByLabel('当前数据库').selectOption('first');
  await expect(panel.getByLabel('SQL', { exact: true })).toHaveValue('SELECT custom_draft');
});

test('MySQL database is optional in connection form and fixed connections have no switcher', async ({ page }) => {
  await page.getByRole('button', { name: '管理数据库', exact: true }).click();
  const panel = page.locator('.database-panel:visible');
  await panel.getByRole('button', { name: '添加数据库', exact: true }).click();
  await page.getByLabel('引擎').selectOption('mysql');
  await expect(page.locator('input[name="database_name"]')).not.toHaveAttribute('required');
  await page.getByLabel('引擎').selectOption('postgres');
  await expect(page.locator('input[name="database_name"]')).toHaveAttribute('required');
  await page.getByRole('button', { name: '取消', exact: true }).click();
  await panel.getByLabel('数据库连接', { exact: true }).selectOption('db-1');
  await expect(panel.getByText('数据库：test（固定）')).toBeVisible();
  await expect(panel.getByLabel('当前数据库')).toHaveCount(0);
});

test('command palette supports keyboard navigation and inserts snippets without executing', async ({ page }) => {
  await page.getByRole('button', { name: '本地终端', exact: true }).click();
  await page.evaluate(() => localStorage.setItem('orbit-snippets', JSON.stringify([{ id: 'example', name: '查看身份', group: '诊断', command: 'whoami' }])));
  await page.getByRole('button', { name: 'Ctrl Shift P 命令面板' }).click();
  const search = page.getByRole('combobox', { name: '搜索命令和服务器' });
  await search.press('ArrowDown');
  await expect(page.getByRole('option').nth(1)).toHaveAttribute('aria-selected', 'true');
  await search.fill('查看身份');
  await search.press('Enter');
  await expect(page.getByRole('dialog', { name: '命令面板' })).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'terminal_write').length)).toBeGreaterThan(0);
  const text = await page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'terminal_write').map((call: any) => new TextDecoder().decode(new Uint8Array(call.args.bytes))).join(''));
  expect(text).toBe('whoami');
});

test('asset context menu edits the selected server and prevents deleting active connections', async ({ page }) => {
  const server = page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' });
  await server.click({ button: 'right' });
  await page.getByRole('menuitem', { name: '编辑连接' }).click();
  await expect(page.getByLabel('名称', { exact: true })).toHaveValue('开发服务器');
  await page.getByRole('button', { name: '取消', exact: true }).click();
  await server.click();
  await server.click({ button: 'right' });
  await expect(page.getByRole('menuitem', { name: '删除服务器' })).toBeDisabled();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('menu')).toHaveCount(0);
});

test('native file drop only uploads inside the visible SFTP panel', async ({ page }) => {
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__, original = internals.invoke;
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'reserve_transfer') return 'drop-transfer';
      return original(command, args, options);
    };
  });
  await page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' }).click();
  await page.getByRole('button', { name: '文件', exact: true }).click();
  await expect(page.getByLabel('远程目录')).toBeEnabled();
  const box = await page.locator('aside.files').boundingBox();
  const drop = async (x: number, y: number) => page.evaluate(async ({ x, y }) => {
    const { emit } = await import('/node_modules/@tauri-apps/api/event.js');
    await emit('tauri://drag-drop', { paths: ['C:\\fixtures\\拖放.txt'], position: { x: x * devicePixelRatio, y: y * devicePixelRatio } });
  }, { x, y });
  await drop(0, 0);
  expect(await page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'transfer').length)).toBe(0);
  await drop(box!.x + 20, box!.y + 20);
  await expect.poll(() => page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'transfer').length)).toBe(1);
  await page.getByRole('button', { name: '关闭文件面板' }).click();
  await drop(box!.x + 20, box!.y + 20);
  expect(await page.evaluate(() => (window as any).calls.filter((call: any) => call.command === 'transfer').length)).toBe(1);
});

test('snippet descriptions and tags persist and are searchable', async ({ page }) => {
  await page.getByRole('button', { name: '管理命令片段', exact: true }).click();
  await page.getByLabel('片段名称').fill('环境检查');
  await page.getByLabel('描述（可选）').fill('查看当前执行身份');
  await page.getByLabel('标签（逗号分隔）').fill('诊断, 身份');
  await page.getByLabel('片段命令').fill('whoami');
  await page.getByRole('button', { name: '保存片段' }).click();
  await page.getByLabel('搜索片段').fill('身份');
  await expect(page.getByText('查看当前执行身份', { exact: true })).toBeVisible();
  const saved = await page.evaluate(() => JSON.parse(localStorage.getItem('orbit-snippets') || '[]'));
  expect(saved[0].tags).toEqual(['诊断', '身份']);
  await page.getByLabel('搜索片段').fill('不存在的标签');
  await expect(page.getByText('查看当前执行身份', { exact: true })).toHaveCount(0);
});

test('bundled terminal fonts load offline and preserve custom font preferences', async ({ page }) => {
  await expect(page.getByRole('button', { name: '设置', exact: true })).toBeVisible();
  const fonts = await page.evaluate(async () => {
    const faces = await Promise.all([400, 700].flatMap(weight => ['normal', 'italic'].map(style => document.fonts.load(`${style} ${weight} 14px "Maple Mono Normal"`))));
    return faces.map(result => result.map(face => face.status));
  });
  expect(fonts).toEqual([['loaded'], ['loaded'], ['loaded'], ['loaded']]);
  await page.evaluate(() => localStorage.setItem('orbit-settings', JSON.stringify({ fontFamily: 'My Custom Mono' })));
  await page.reload();
  await page.getByRole('button', { name: '设置', exact: true }).click();
  await page.getByRole('button', { name: '终端', exact: true }).click();
  await expect(page.getByLabel('终端字体', { exact: true })).toHaveValue('My Custom Mono');
});

test('catppuccin 4-flavor full UI themes, bundled Maple Mono, and ligatures toggle persist', async ({ page }) => {
  await expect(page.getByRole('button', { name: '设置', exact: true })).toBeVisible();
  const mapleStatuses = await page.evaluate(async () => {
    const faces = await Promise.all([400, 700].flatMap(weight => ['normal', 'italic'].map(style => document.fonts.load(`${style} ${weight} 14px "Maple Mono"`))));
    return faces.map(result => result.some(face => face.status === 'loaded'));
  });
  expect(mapleStatuses).toEqual([true, true, true, true]);

  const cases = [
    { id: 'catppuccin-latte', scheme: 'light', accent: '#8839ef', bg: '#eff1f5' },
    { id: 'catppuccin-frappe', scheme: 'dark', accent: '#ca9ee6', bg: '#303446' },
    { id: 'catppuccin-macchiato', scheme: 'dark', accent: '#c6a0f6', bg: '#24273a' },
    { id: 'catppuccin-mocha', scheme: 'dark', accent: '#cba6f7', bg: '#1e1e2e' },
  ];
  for (const item of cases) {
    await page.getByRole('button', { name: '设置', exact: true }).click();
    await page.getByRole('button', { name: `选择主题 ${item.id}`, exact: true }).click();
    await page.getByRole('button', { name: '保存设置' }).click();
    const state = await page.evaluate(() => {
      const app = document.querySelector('.app')!;
      const cs = getComputedStyle(app);
      return {
        scheme: app.getAttribute('data-scheme'),
        theme: app.getAttribute('data-theme'),
        accent: cs.getPropertyValue('--accent').trim().toLowerCase(),
        bg: cs.getPropertyValue('--bg-app').trim().toLowerCase(),
      };
    });
    expect(state).toEqual({ scheme: item.scheme, theme: item.id, accent: item.accent, bg: item.bg });
  }

  await page.getByRole('button', { name: '设置', exact: true }).click();
  await page.getByLabel('终端主题').selectOption('nord');
  await page.getByRole('button', { name: '终端', exact: true }).click();
  const ligatureCheckbox = page.getByLabel(/启用字体连字/);
  await expect(ligatureCheckbox).toBeChecked();
  await ligatureCheckbox.uncheck();
  await page.getByRole('button', { name: '保存设置' }).click();

  await expect(page.locator('.app')).not.toHaveAttribute('data-theme', /.+/);
  await expect(page.locator('.app')).toHaveAttribute('data-ligatures', 'off');
  await page.reload();
  await expect(page.locator('.app')).toHaveAttribute('data-ligatures', 'off');
  await expect(page.locator('.app')).not.toHaveAttribute('data-theme', /.+/);
});

test('updater separates download and install confirmation and reports failures', async ({ page }) => {
  await expect(page.getByRole('button', { name: '设置', exact: true })).toBeVisible();
  await page.evaluate(async () => {
    const { mockIPC } = await import('/node_modules/@tauri-apps/api/mocks.js' as string);
    (window as any).updateCalls = [];
    mockIPC(async (command: string) => {
      (window as any).updateCalls.push(command);
      if (command === 'plugin:updater|check') return { rid: 88, currentVersion: '0.1.1', version: '0.1.2', body: '验证新版', rawJson: {} };
      if (command === 'plugin:updater|download') return 89;
      if (command === 'plugin:updater|install') throw '安装程序无法启动';
      return null;
    });
  });
  await page.getByRole('button', { name: '设置', exact: true }).click();
  await page.getByRole('button', { name: '关于', exact: true }).click();
  await page.getByRole('button', { name: '检查更新', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: '软件更新' });
  await expect(dialog.getByText('验证新版')).toBeVisible();
  await expect(dialog.getByRole('button', { name: '安装并重启' })).toHaveCount(0);
  await dialog.getByRole('button', { name: '下载更新' }).click();
  await expect(dialog.getByText(/签名验证通过/)).toBeVisible();
  expect(await page.evaluate(() => (window as any).updateCalls.includes('plugin:updater|install'))).toBe(false);
  await dialog.getByRole('button', { name: '稍后' }).click();
  await page.getByRole('button', { name: '检查更新', exact: true }).click();
  await dialog.getByRole('button', { name: '安装并重启' }).click();
  await expect(dialog.getByRole('alert')).toContainText('安装程序无法启动');
  await expect(dialog.getByRole('button', { name: '安装并重启' })).toBeEnabled();
});

test('automatic update preference is persisted', async ({ page }) => {
  await page.getByRole('button', { name: '设置', exact: true }).click();
  await page.getByRole('button', { name: '关于', exact: true }).click();
  await page.getByLabel('启动时自动检查更新').uncheck();
  await page.getByRole('button', { name: '保存设置' }).click();
  expect(await page.evaluate(() => JSON.parse(localStorage.getItem('orbit-settings')!).autoUpdate)).toBe(false);
});


test('monitor four tabs display disk mounts, kill processes, filter listening ports, and parse ping diagnostics', async ({ page }) => {
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__, original = internals.invoke;
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'request' && args.action === 'monitor.stats') {
        return {
          cpu_usage: 24.5, mem_percent: 51.2, disk_percent: 42.0,
          mem_used_mb: 4096, mem_total_mb: 8192, disk_used: '42G', disk_total: '100G',
          uptime: '12 days', load_avg: '0.45 0.30 0.25',
          net_rx_bytes: 100000, net_tx_bytes: 50000, net_interface: 'eth0',
          disks: [{ filesystem: '/dev/vda1', mount_point: '/data', total: '500G', used: '120G', available: '380G', percent: 24 }],
          os_name: 'Ubuntu 24.04', kernel: '6.8.0', cpu_model: 'AMD EPYC', cpu_cores: 8,
          hostname: 'prod-node-1', ip_addresses: '10.0.0.10', tcp_established: 18, tcp_listen: 6,
        };
      }
      if (command === 'request' && args.action === 'monitor.processes') {
        return [{ pid: 9334, user: 'root', cpu: 19.4, mem: 5.7, rss: 102400, stat: 'Ssl', command: '/usr/bin/gaussdb' }];
      }
      if (command === 'request' && args.action === 'monitor.ports') {
        return [
          { proto: 'tcp', local_address: '0.0.0.0', port: '8080', pid: 9334, process_name: 'gaussdb', state: 'LISTEN' },
          { proto: 'udp', local_address: '127.0.0.1', port: '5353', pid: 500, process_name: 'mdns', state: 'UNCONN' },
        ];
      }
      if (command === 'request' && args.action === 'monitor.kill') {
        (window as any).calls.push({ command, args });
        return null;
      }
      if (command === 'request' && args.action === 'exec' && String(args.args?.command || '').includes('ping')) {
        return 'PING 1.1.1.1\n4 packets transmitted, 4 received, 0% packet loss, time 3001ms\nrtt min/avg/max/mdev = 10.10/12.50/15.20/1.20 ms';
      }
      return original(command, args, options);
    };
  });
  await page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' }).click();
  await page.getByRole('button', { name: '监控', exact: true }).click();
  await expect(page.getByText('/data', { exact: true })).toBeVisible();
  await expect(page.getByText('Ubuntu 24.04', { exact: true })).toBeVisible();

  await page.getByRole('tab', { name: /进程/ }).click();
  await expect(page.getByRole('cell', { name: '/usr/bin/gaussdb' })).toBeVisible();
  page.once('dialog', dialog => dialog.accept());
  await page.getByRole('button', { name: '终止', exact: true }).click();
  await expect.poll(() => page.evaluate(() => (window as any).calls.filter((c: any) => c.args?.action === 'monitor.kill').length)).toBe(1);

  await page.getByRole('tab', { name: /端口监听/ }).click();
  await expect(page.getByRole('cell', { name: '8080' })).toBeVisible();
  await page.getByRole('button', { name: 'UDP', exact: true }).click();
  await expect(page.getByRole('cell', { name: '8080' })).toHaveCount(0);
  await expect(page.getByRole('cell', { name: '5353' })).toBeVisible();

  await page.getByRole('tab', { name: '网络诊断', exact: true }).click();
  await page.getByRole('button', { name: '开始检测', exact: true }).click();
  await expect(page.getByText('12.50 ms')).toBeVisible();
});

test('SFTP supports bottom dock, packed folder transfer, dynamic snippets, proxy fields, and broadcast bar', async ({ page }) => {
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__, original = internals.invoke;
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'plugin:dialog|open' && args?.options?.directory) return 'C:\\fixtures\\release-bundle';
      if (command === 'reserve_transfer') return 'dir-transfer-1';
      if (command === 'transfer_dir_packed') { (window as any).packedUpload = args; return null; }
      return original(command, args, options);
    };
  });

  await page.getByLabel('新增', { exact: true }).click();
  await page.locator('.new-menu').getByRole('button', { name: '添加服务器', exact: true }).click();
  await page.getByLabel('代理类型').selectOption('socks5');
  await expect(page.getByLabel('代理主机')).toBeVisible();
  await page.getByRole('button', { name: '取消', exact: true }).click();

  await page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' }).click();
  await page.getByRole('button', { name: '文件', exact: true }).click();
  await page.getByRole('button', { name: '底部停靠', exact: true }).click();
  await expect(page.locator('aside.files.bottom-dock')).toBeVisible();
  await page.getByRole('button', { name: '上传文件夹', exact: true }).click();
  await expect.poll(() => page.evaluate(() => (window as any).packedUpload?.upload)).toBe(true);
  await page.getByRole('button', { name: '关闭文件面板' }).click();

  await page.getByRole('button', { name: '片段', exact: true }).click();
  await page.getByLabel('片段名称').fill('查看服务日志');
  await page.getByLabel('片段命令').fill('journalctl -u {{service:nginx}} -n {{lines:50}}');
  await page.getByRole('button', { name: '保存片段' }).click();
  await page.getByRole('button', { name: '填参插入', exact: true }).click();
  await page.getByLabel('参数 service').fill('api-gateway');
  await expect(page.locator('.snippet-preview code')).toHaveText('journalctl -u api-gateway -n 50');
  await page.getByRole('button', { name: '插入终端', exact: true }).click();

  await page.getByRole('button', { name: '群发命令', exact: true }).click();
  await page.getByLabel('群发命令输入').fill('ls @proj');
  await expect(page.locator('.assist-strip').getByRole('button', { name: /projects/ })).toBeVisible();
  await page.locator('.assist-strip').getByRole('button', { name: /projects/ }).click();
  await expect(page.getByLabel('群发命令输入')).toHaveValue('ls /home/dev/projects ');
});

test('AI Agent supports 3-tier execution policies, auto-approved read-only steps, and formatted Markdown', async ({ page }) => {
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__, original = internals.invoke;
    let aiTurn = 0;
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'ai_chat') {
        aiTurn += 1;
        if (aiTurn === 1) {
          return '先采集只读系统指标：\n```execute\nuptime\nfree -h\n```';
        }
        return [
          '## 141 环境压力评估',
          '',
          '| 指标 | 数值 | 判断 |',
          '| --- | --- | --- |',
          '| 负载 | 2.60 | 5~15 分钟回落 |',
          '',
          '```bash',
          '# 排查磁盘 IO',
          'pidstat -d 5 3 | head -n 20',
          '```'
        ].join('\n');
      }
      return original(command, args, options);
    };
  });

  await page.getByRole('button', { name: 'AI', exact: true }).click();
  await page.getByLabel('AI 服务器上下文').selectOption('server-1');
  await page.getByLabel('Agent 模式（执行前确认）').check();
  await page.getByLabel('AI 执行权限').selectOption('auto_approve_safe');
  await page.getByLabel('AI 消息').fill('检查机器压力');
  await page.getByRole('button', { name: '发送', exact: true }).click();

  await expect(page.locator('.ai-step-card.status-succeeded')).toBeVisible();
  await expect(page.locator('.ai-step-auto')).toHaveText('自动审批');
  await expect(page.locator('.md-table th')).toHaveText(['指标', '数值', '判断']);
  await expect(page.locator('.md-table td').nth(2)).toHaveText('5~15 分钟回落');
  await expect(page.locator('.ai-code-card pre code')).toContainText('pidstat -d 5 3 | head -n 20');
  await expect(page.locator('.ai-panel del')).toHaveCount(0);
});

test('Plugin system installs online plugins, pins to right dock, and renders declarative L3 UI panels', async ({ page }) => {
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__, original = internals.invoke;
    let installed: any[] = [];
    const catalog = () => ({
      pluginsDir: 'C:\\Users\\dev\\AppData\\Roaming\\orbit\\plugins',
      installed
    });
    const registry = () => ({
      sources: [{ name: 'Orbit Official Plugins', url: 'https://raw.githubusercontent.com/ibreez3/orbit-plugins/main/registry.json', builtin: true }],
      errors: [],
      fetchedAt: '2026-12-22T00:00:00Z',
      plugins: [{
        id: 'com.orbit.aliyun',
        name: '阿里云 ECS 与安全组',
        version: '1.0.0',
        author: 'Orbit Official',
        category: '云厂商对接',
        runtimeType: 'process',
        description: '同步阿里云 ECS',
        icon: 'cloud',
        permissions: ['inventory.provide', 'panel.render'],
        downloadUrl: 'https://raw.githubusercontent.com/ibreez3/orbit-plugins/main/dist/com.orbit.aliyun-1.0.0.tar.gz',
        sha256: 'abc123',
        size: 4096,
        official: true,
        sourceName: 'Orbit Official Plugins',
        sourceUrl: 'https://raw.githubusercontent.com/ibreez3/orbit-plugins/main/registry.json',
        installed: installed.some(p => p.id === 'com.orbit.aliyun'),
        installedVersion: installed.find(p => p.id === 'com.orbit.aliyun')?.manifest.version,
        updateAvailable: false
      }]
    });
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'request' && args?.action === 'plugins.list') return catalog();
      if (command === 'request' && args?.action === 'plugins.fetch_registry') return registry();
      if (command === 'request' && args?.action === 'plugins.install_remote') {
        installed = [{
          id: 'com.orbit.aliyun',
          path: 'C:\\plugins\\com.orbit.aliyun',
          enabled: true,
          pinned: true,
          pinOrder: 0,
          config: { regions: 'cn-hangzhou' },
          configuredSecrets: ['accessKeyId'],
          manifest: {
            apiVersion: 'orbit.plugin/v1',
            id: 'com.orbit.aliyun',
            name: '阿里云 ECS 与安全组',
            version: '1.0.0',
            author: 'Orbit',
            description: '同步阿里云 ECS 实例',
            runtime: { type: 'process', command: 'python3', args: ['bin/main.py'], timeoutMs: 15000 },
            configSchema: [],
            secrets: [],
            permissions: ['inventory.provide', 'panel.render'],
            contributes: {
              inventoryProvider: { id: 'aliyun-ecs', title: '阿里云 ECS', icon: 'cloud', syncIntervalSec: 300 },
              panels: [{ id: 'aliyun-ecs-panel', title: '阿里云 ECS', icon: 'cloud', location: 'right_dock', scope: 'any' }],
              highlights: [],
              snippets: []
            }
          }
        }];
        return catalog();
      }
      if (command === 'request' && args?.action === 'plugins.call' && args?.args?.method === 'panel.render') {
        return {
          toasts: [],
          result: {
            title: '阿里云 ECS 与安全组',
            blocks: [
              { type: 'stats_row', items: [{ label: 'ECS 总数', value: '2', tone: 'default' }, { label: '运行中', value: '2', tone: 'success' }] },
              {
                type: 'table',
                title: 'ECS 实例列表',
                searchable: true,
                columns: [{ key: 'name', title: '实例名' }, { key: 'ip', title: 'IP' }],
                rows: [{ id: 'i-1', cells: { name: 'prod-api-01', ip: '47.96.1.10' }, rowActions: [] }]
              }
            ]
          }
        };
      }
      if (command === 'request' && args?.action === 'plugins.sync_inventory') {
        return { pluginId: 'com.orbit.aliyun', created: 2, updated: 0, total: 2 };
      }
      return original(command, args, options);
    };
  });

  await page.getByRole('button', { name: '设置', exact: true }).click();
  await page.getByRole('button', { name: '插件', exact: true }).click();
  await page.getByRole('button', { name: '在线安装', exact: true }).click();
  await expect(page.getByText('已安装 阿里云 ECS 与安全组 v1.0.0')).toBeVisible();
  await page.getByRole('button', { name: '打开面板', exact: true }).click();

  await expect(page.locator('.plugin-drawer-panel')).toBeVisible();
  await expect(page.locator('.plugin-stat strong').first()).toHaveText('2');
  await expect(page.locator('.plugin-drawer-panel .md-table td').first()).toHaveText('prod-api-01');
  await page.getByRole('button', { name: '同步资产', exact: true }).click();
  await expect(page.locator('.plugin-toast')).toContainText('新增 2 台');
});

test('Rapidly switching between plugins discards stale out-of-order panel responses', async ({ page }) => {
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__, original = internals.invoke;
    const makePlugin = (id: string, name: string, panelId: string, title: string, icon: string, pinOrder: number) => ({
      id,
      path: `C:\\plugins\\${id}`,
      enabled: true,
      pinned: true,
      pinOrder,
      config: {},
      configuredSecrets: [],
      manifest: {
        apiVersion: 'orbit.plugin/v1',
        id,
        name,
        version: '1.0.0',
        author: 'Orbit',
        description: name,
        runtime: { type: 'process', command: 'python3', args: ['bin/main.py'], timeoutMs: 15000 },
        configSchema: [],
        secrets: [],
        permissions: ['panel.render'],
        contributes: {
          panels: [{ id: panelId, title, icon, location: 'right_dock', scope: 'any' }],
          highlights: [],
          snippets: []
        }
      }
    });
    const catalog = {
      pluginsDir: 'C:\\plugins',
      installed: [
        makePlugin('com.orbit.tencent', '腾讯云 CVM', 'tencent-cvm-panel', '腾讯云 CVM', 'cloud.bolt', 0),
        makePlugin('com.orbit.docker', 'Docker 容器', 'docker-containers', 'Docker 容器', 'shippingbox', 1)
      ]
    };
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'request' && args?.action === 'plugins.list') return catalog;
      if (command === 'request' && args?.action === 'plugins.call' && args?.args?.method === 'panel.render') {
        const pluginId = args?.args?.plugin_id;
        if (pluginId === 'com.orbit.tencent') {
          await new Promise(resolve => setTimeout(resolve, 220));
          return {
            toasts: [],
            result: {
              title: '腾讯云 CVM 与安全组',
              blocks: [{ type: 'empty_state', title: '腾讯云插件待配置', message: '尚未配置腾讯云 SecretId' }]
            }
          };
        }
        await new Promise(resolve => setTimeout(resolve, 15));
        return {
          toasts: [],
          result: {
            title: 'Docker 容器管理',
            blocks: [{ type: 'empty_state', title: '未连接服务器', message: '请先连接 SSH 服务器查看 Docker 容器' }]
          }
        };
      }
      return original(command, args, options);
    };
  });

  await page.getByRole('button', { name: '设置', exact: true }).click();
  await page.getByRole('button', { name: '插件', exact: true }).click();
  await page.getByRole('button', { name: '重新扫描', exact: true }).click();
  await page.getByRole('button', { name: '关闭', exact: true }).click();

  await page.getByRole('button', { name: '腾讯云 CVM', exact: true }).click();
  await page.getByRole('button', { name: 'Docker 容器', exact: true }).click();

  await expect(page.locator('.plugin-drawer-panel h2')).toHaveText('Docker 容器管理');
  await expect(page.locator('.plugin-drawer-panel')).toContainText('未连接服务器');

  await page.waitForTimeout(300);

  await expect(page.locator('.plugin-drawer-panel h2')).toHaveText('Docker 容器管理');
  await expect(page.locator('.plugin-drawer-panel')).not.toContainText('腾讯云插件待配置');
});

test('Online plugin marketplace installs verified plugins, supports upgrades, and allows custom GitHub URLs', async ({ page }) => {
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__, original = internals.invoke;
    let installed: any[] = [];
    const sources: any[] = [
      { name: 'Orbit Official Plugins', url: 'https://raw.githubusercontent.com/ibreez3/orbit-plugins/main/registry.json', builtin: true }
    ];
    const catalog = () => ({ pluginsDir: 'C:\\plugins', installed });
    const registry = () => ({
      sources,
      errors: [],
      fetchedAt: '2026-12-09T00:00:00Z',
      plugins: [{
        id: 'com.orbit.docker',
        name: 'Docker 容器管理',
        version: '1.1.0',
        author: 'Orbit Official',
        category: '容器与运维',
        runtimeType: 'process',
        description: '远程 Docker 管理工作台',
        icon: 'shippingbox',
        permissions: ['ssh.exec', 'panel.render'],
        downloadUrl: 'https://raw.githubusercontent.com/ibreez3/orbit-plugins/main/dist/com.orbit.docker-1.1.0.tar.gz',
        sha256: 'abc123',
        size: 8192,
        official: true,
        sourceName: 'Orbit Official Plugins',
        sourceUrl: sources[0].url,
        installed: installed.some(p => p.id === 'com.orbit.docker'),
        installedVersion: installed.find(p => p.id === 'com.orbit.docker')?.manifest.version,
        updateAvailable: installed.some(p => p.id === 'com.orbit.docker' && p.manifest.version === '1.0.0')
      }]
    });
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'request' && args?.action === 'plugins.list') return catalog();
      if (command === 'request' && args?.action === 'plugins.fetch_registry') return registry();
      if (command === 'request' && args?.action === 'plugins.install_remote') {
        const url = String(args?.args?.url || '');
        const pid = url.includes('docker') ? 'com.orbit.docker' : 'com.community.k8s';
        installed = installed.filter(p => p.id !== pid);
        installed.push({
          id: pid,
          path: `C:\\plugins\\${pid}`,
          enabled: true,
          pinned: true,
          pinOrder: 0,
          config: {},
          configuredSecrets: [],
          manifest: {
            apiVersion: 'orbit.plugin/v1',
            id: pid,
            name: pid === 'com.orbit.docker' ? 'Docker 容器管理' : 'K8s 社区插件',
            version: '1.1.0',
            author: 'Orbit',
            description: 'Installed remotely',
            runtime: { type: 'process', command: 'python3', args: ['bin/main.py'], timeoutMs: 15000 },
            configSchema: [],
            secrets: [],
            permissions: ['panel.render'],
            contributes: { panels: [], highlights: [], snippets: [] }
          }
        });
        return catalog();
      }
      if (command === 'request' && args?.action === 'plugins.add_registry') {
        sources.push({ name: args?.args?.name || '内网源', url: args?.args?.url, builtin: false });
        return sources;
      }
      return original(command, args, options);
    };
  });

  await page.getByRole('button', { name: '设置', exact: true }).click();
  await page.getByRole('button', { name: '插件', exact: true }).click();
  await expect(page.getByText('在线插件市场 (1)')).toBeVisible();
  await page.getByRole('button', { name: '在线安装', exact: true }).click();
  await expect(page.getByText('已安装 Docker 容器管理 v1.1.0')).toBeVisible();

  await page.getByLabel('自定义插件 URL').fill('https://github.com/alice/orbit-plugin-k8s');
  await page.getByRole('button', { name: '从 URL 安装', exact: true }).click();
  await expect(page.getByText('自定义插件安装成功')).toBeVisible();
  await expect(page.getByText('K8s 社区插件')).toBeVisible();

  await page.getByLabel('插件源名称').fill('公司内网源');
  await page.getByLabel('插件源 URL').fill('https://git.corp.local/orbit-plugins/registry.json');
  await page.getByRole('button', { name: '添加源', exact: true }).click();
  await expect(page.getByText('已添加自定义插件源并同步索引')).toBeVisible();
});

test('Plugin declarative tables support select-all checkboxes and bulk actions', async ({ page }) => {
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__, original = internals.invoke;
    let lastBatchPayload: any = null;
    const catalog = {
      pluginsDir: 'C:\\plugins',
      installed: [{
        id: 'com.orbit.docker',
        path: 'C:\\plugins\\com.orbit.docker',
        enabled: true,
        pinned: true,
        pinOrder: 0,
        config: {},
        configuredSecrets: [],
        manifest: {
          apiVersion: 'orbit.plugin/v1',
          id: 'com.orbit.docker',
          name: 'Docker 容器管理',
          version: '1.1.1',
          author: 'Orbit Official',
          description: 'Docker',
          runtime: { type: 'process', command: 'python3', args: ['bin/main.py'], timeoutMs: 25000 },
          configSchema: [],
          secrets: [],
          permissions: ['panel.render', 'ssh.exec'],
          contributes: {
            panels: [{ id: 'docker-containers', title: 'Docker 管理', icon: 'shippingbox', location: 'right_dock', scope: 'ssh_session' }],
            highlights: [],
            snippets: []
          }
        }
      }]
    };
    let rows = [
      { id: 'c1', cells: { name: 'api-1', status: 'Exited (137)' }, rowActions: [] },
      { id: 'c2', cells: { name: 'api-2', status: 'Exited (0)' }, rowActions: [] }
    ];
    const renderDoc = () => ({
      title: 'Docker · 141环境',
      blocks: [{
        type: 'table',
        title: '容器列表',
        searchable: true,
        columns: [{ key: 'name', title: '容器名' }, { key: 'status', title: '状态' }],
        bulkActions: [{ id: 'batch_remove_containers', label: '批量删除', style: 'danger' }],
        rows
      }]
    });
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'request' && args?.action === 'plugins.list') return catalog;
      if (command === 'request' && args?.action === 'plugins.fetch_registry') return { sources: [], plugins: [], errors: [], fetchedAt: '' };
      if (command === 'request' && args?.action === 'plugins.call' && args?.args?.method === 'panel.render') {
        return { toasts: [], result: renderDoc() };
      }
      if (command === 'request' && args?.action === 'plugins.call' && args?.args?.method === 'panel.action') {
        lastBatchPayload = args?.args?.params?.payload;
        const removed = new Set(lastBatchPayload?.ids || []);
        rows = rows.filter(r => !removed.has(r.id));
        return {
          toasts: [],
          result: {
            toast: { level: 'success', message: `已批量删除 ${removed.size} 个容器` },
            panel: renderDoc()
          }
        };
      }
      return original(command, args, options);
    };
  });

  await page.getByRole('button', { name: '设置', exact: true }).click();
  await page.getByRole('button', { name: '插件', exact: true }).click();
  await page.getByRole('button', { name: '重新扫描', exact: true }).click();
  await page.getByRole('button', { name: '关闭', exact: true }).click();

  await page.getByRole('button', { name: 'Docker 管理', exact: true }).click();
  await expect(page.locator('.plugin-drawer-panel')).toBeVisible();
  await page.getByLabel('全选 容器列表').check();
  await expect(page.getByText('已选 2 项')).toBeVisible();
  await page.getByRole('button', { name: '批量删除', exact: true }).click();
  await expect(page.locator('.plugin-toast')).toContainText('已批量删除 2 个容器');
});

test('plugin forms submit defaults and open local reports', async ({ page }) => {
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__, original = internals.invoke;
    (window as any).__submittedPayload = null;
    (window as any).__openedLocalPath = null;
    const catalog = {
      pluginsDir: 'C:\\plugins',
      installed: [{
        id: 'com.orbit.jmeter',
        path: 'C:\\plugins\\com.orbit.jmeter',
        enabled: true,
        pinned: true,
        pinOrder: 0,
        config: {},
        configuredSecrets: [],
        manifest: {
          apiVersion: 'orbit.plugin/v1',
          id: 'com.orbit.jmeter',
          name: 'JMeter 压测控制台',
          version: '1.0.0',
          author: 'Orbit Official',
          description: 'JMeter',
          runtime: { type: 'process', command: 'python', args: ['bin/main.py'], timeoutMs: 120000 },
          configSchema: [],
          secrets: [],
          permissions: ['panel.render', 'ssh.exec', 'sftp.transfer', 'servers.read'],
          contributes: {
            panels: [{ id: 'jmeter-console', title: 'JMeter 压测', icon: 'gauge.with.dots.needle.67percent', location: 'right_dock', scope: 'ssh_session' }],
            highlights: [],
            snippets: []
          }
        }
      }]
    };
    const renderDoc = () => ({
      title: 'JMeter · 开发服务器',
      blocks: [
        {
          type: 'form',
          title: '新建压测任务',
          submitAction: 'precheck',
          submitLabel: '执行预检并上传',
          fields: [
            {
              key: 'mode',
              label: '压测模式',
              type: 'select',
              default: 'local',
              options: [
                { label: '单机', value: 'local' },
                { label: '分布式', value: 'distributed' }
              ]
            },
            { key: 'report', label: '生成 HTML 报告', type: 'boolean', default: true },
            { key: 'threads', label: '并发线程数', type: 'number', default: 10 },
            { key: 'jmxLocal', label: '本地 .jmx 文件', type: 'file', extensions: ['jmx'] }
          ]
        },
        {
          type: 'action_bar',
          actions: [{ id: 'open_report', label: '打开报告', style: 'primary' }]
        }
      ]
    });
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'open_local_path') {
        (window as any).__openedLocalPath = args?.path;
        return null;
      }
      if (command === 'request' && args?.action === 'plugins.list') return catalog;
      if (command === 'request' && args?.action === 'plugins.fetch_registry') return { sources: [], plugins: [], errors: [], fetchedAt: '' };
      if (command === 'request' && args?.action === 'plugins.call' && args?.args?.method === 'panel.render') {
        return { toasts: [], result: renderDoc() };
      }
      if (command === 'request' && args?.action === 'plugins.call' && args?.args?.method === 'panel.action') {
        if (args?.args?.params?.actionId === 'precheck') {
          (window as any).__submittedPayload = args?.args?.params?.payload;
          return { toasts: [], result: { panel: renderDoc() } };
        }
        if (args?.args?.params?.actionId === 'open_report') {
          return { toasts: [], result: { openPath: 'C:\\data\\report\\index.html' } };
        }
      }
      return original(command, args, options);
    };
  });

  await page.getByRole('button', { name: '设置', exact: true }).click();
  await page.getByRole('button', { name: '插件', exact: true }).click();
  await page.getByRole('button', { name: '重新扫描', exact: true }).click();
  await page.getByRole('button', { name: '关闭', exact: true }).click();

  await page.getByRole('button', { name: 'JMeter 压测', exact: true }).click();
  await expect(page.locator('.plugin-drawer-panel')).toBeVisible();
  await page.getByRole('button', { name: '执行预检并上传', exact: true }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__submittedPayload)).toEqual({
    mode: 'local',
    report: 'true',
    threads: '10',
    jmxLocal: ''
  });
  await page.getByRole('button', { name: '打开报告', exact: true }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__openedLocalPath)).toBe('C:\\data\\report\\index.html');
});

test('Unified import dialog previews and imports Xshell sessions with relative folder hierarchy', async ({ page }) => {
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__, original = internals.invoke;
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'request' && args?.action === 'xshell.preview') {
        return {
          sourcePath: 'C:\\Users\\dev\\Documents\\NetSarang Computer\\7\\Xshell\\Sessions',
          warnings: [],
          candidates: [
            {
              candidateKey: 'xsh:0:Prod/api-01.xsh',
              alias: 'prod-api-01',
              host: '10.0.10.21',
              port: 22,
              username: 'ops',
              authType: 'password',
              relativeFolder: 'Prod/Core',
              status: 'new',
              defaultSelected: true,
              warnings: ['Xshell 保存的密码为本机加密格式，导入后需手动补全密码'],
            },
            {
              candidateKey: 'xsh:1:dev-box.xsh',
              alias: '开发服务器',
              host: '10.0.0.10',
              port: 22,
              username: 'dev',
              authType: 'password',
              status: 'conflict_existing',
              existingServerName: '开发服务器',
              defaultSelected: false,
              warnings: [],
            },
          ],
        };
      }
      if (command === 'request' && args?.action === 'xshell.apply') {
        (window as any).calls.push({ command, args });
        return { importedCount: 1, updatedCount: 1, skippedCount: 0, createdServerIds: ['srv-xsh-1'], warnings: [] };
      }
      return original(command, args, options);
    };
  });

  await page.getByRole('button', { name: '导入 Xshell / SSH', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: '从 Xshell 导入主机' });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByText('Prod/Core')).toBeVisible();
  await dialog.getByLabel('冲突处理 开发服务器').selectOption('update_non_secret_fields');
  await dialog.getByRole('button', { name: '开始导入 (2)' }).click();
  await expect(dialog.getByRole('status')).toContainText('新增 1 台，更新 1 台');
  const applyCall = await page.evaluate(() => (window as any).calls.find((c: any) => c.args?.action === 'xshell.apply'));
  expect(applyCall.args.args.input.preserveFolders).toBe(true);
  expect(applyCall.args.args.input.tagNames).toEqual(['xshell']);
});

test('database panel stacks above active terminal', async ({ page }) => {
  await page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' }).click();
  await expect(page.getByText('已连接', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: '测试数据库', exact: true }).click();
  const dbPanel = page.locator('.database-panel:visible');
  await expect(dbPanel).toBeVisible();
  const hit = await page.evaluate(() => {
    const panel = document.querySelector('.database-panel')!;
    const rect = panel.getBoundingClientRect();
    const center = document.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2);
    const header = document.elementFromPoint(rect.left + 80, rect.top + 20);
    return { center: panel.contains(center), header: panel.contains(header) };
  });
  expect(hit).toEqual({ center: true, header: true });
});

test('Ctrl+K stays in terminal, Ctrl+Shift+K focuses quick connect, and empty Enter does not connect', async ({ page }) => {
  await page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' }).click();
  await expect(page.getByText('已连接', { exact: true })).toBeVisible();
  await page.locator('.xterm-helper-textarea').focus();
  await page.keyboard.press('Control+k');
  await expect(page.getByLabel('快速连接')).not.toBeFocused();
  await page.keyboard.press('Control+Shift+K');
  await expect(page.getByLabel('快速连接')).toBeFocused();
  await expect(page.locator('.quick-results')).toBeVisible();
  await page.keyboard.press('Enter');
  expect(await page.evaluate(() => (window as any).calls.filter((c: any) => c.command === 'connect').length)).toBe(1);
  await page.locator('.workspace').click({ position: { x: 10, y: 10 } });
  await expect(page.locator('.quick-results')).toHaveCount(0);
});

test('AI config modal portals to .app above toolbar and SFTP, traps focus, and closes on Escape', async ({ page }) => {
  await page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' }).click();
  await expect(page.getByText('已连接', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'AI', exact: true }).click();
  await page.getByRole('button', { name: '模型配置' }).click();
  const dialog = page.getByRole('dialog', { name: 'AI 模型配置' });
  await expect(dialog).toBeVisible();
  const check = await page.evaluate(() => {
    const scrim = document.querySelector('.scrim')!;
    const hit = document.elementFromPoint(100, 18);
    const toolbarZ = Number(getComputedStyle(document.querySelector('.global-toolbar')!).zIndex) || 0;
    return {
      parentIsApp: scrim.parentElement?.classList.contains('app') ?? false,
      topCoversToolbar: scrim.contains(hit),
      focusInsideModal: scrim.contains(document.activeElement),
      zIndex: Number(getComputedStyle(scrim).zIndex),
      toolbarZ,
    };
  });
  expect(check.parentIsApp).toBe(true);
  expect(check.topCoversToolbar).toBe(true);
  expect(check.focusInsideModal).toBe(true);
  expect(check.zIndex).toBeGreaterThan(check.toolbarZ);
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);
});

test('settings dialog focuses inside modal, closes on Escape, and updates dynamic shortcut hints', async ({ page }) => {
  await page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' }).click();
  await page.locator('.xterm-helper-textarea').focus();
  await page.keyboard.press('Control+,');
  const dialog = page.getByRole('dialog', { name: '设置' });
  await expect(dialog).toBeVisible();
  expect(await page.evaluate(() => document.querySelector('.scrim')?.contains(document.activeElement) ?? false)).toBe(true);
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);

  await page.getByRole('button', { name: '设置', exact: true }).click();
  await page.getByRole('button', { name: '快捷键', exact: true }).click();
  await page.getByLabel('命令面板快捷键').focus();
  await page.keyboard.press('Control+Alt+P');
  await page.getByRole('button', { name: '保存设置' }).click();
  await expect(page.getByRole('button', { name: 'Ctrl Alt P 命令面板' })).toBeVisible();
});

test('workspace menus are mutually exclusive and close on outside click and Escape', async ({ page }) => {
  await page.getByLabel('新增', { exact: true }).click();
  await expect(page.locator('details.workspace-menu[open]')).toHaveCount(1);
  await page.getByLabel('工作区操作').click();
  await expect(page.locator('details.workspace-menu[open]')).toHaveCount(1);
  await expect(page.locator('.new-menu')).not.toHaveAttribute('open', '');
  await page.keyboard.press('Escape');
  await expect(page.locator('details.workspace-menu[open]')).toHaveCount(0);
  await page.getByLabel('工作区操作').click();
  await expect(page.locator('details.workspace-menu[open]')).toHaveCount(1);
  await page.locator('.home').click({ position: { x: 20, y: 20 } });
  await expect(page.locator('details.workspace-menu[open]')).toHaveCount(0);
});

test('bottom asset context menu stays within viewport and closes on clicking another row', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 640 });
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__, original = internals.invoke;
    const list = Array.from({ length: 14 }, (_, i) => ({
      id: `srv-${i}`, name: `节点-${i}`, host: `10.0.1.${i}`, port: 22, username: 'ops', auth_type: 'password', jump_server_id: ''
    }));
    internals.invoke = (command: string, args: any, options: unknown) => command === 'servers' ? Promise.resolve(list) : original(command, args, options);
  });
  await page.getByRole('button', { name: '首页添加服务器' }).click();
  await page.getByLabel('名称', { exact: true }).fill('触发刷新');
  await page.getByLabel('主机地址').fill('10.0.9.9');
  await page.getByLabel('用户名', { exact: true }).fill('ops');
  await page.getByLabel('密码', { exact: true }).fill('pw');
  await page.getByRole('button', { name: '保存服务器' }).click();
  const lastRow = page.getByRole('button', { name: '节点-13 ops@10.0.1.13' });
  await lastRow.scrollIntoViewIfNeeded();
  await lastRow.click({ button: 'right' });
  const menu = page.getByRole('menu', { name: '节点-13 操作' });
  await expect(menu).toBeVisible();
  const box = (await menu.boundingBox())!;
  expect(box.y).toBeGreaterThanOrEqual(0);
  expect(box.y + box.height).toBeLessThanOrEqual(640);
  await page.getByRole('button', { name: '节点-12 ops@10.0.1.12' }).click({ button: 'right' });
  await expect(page.getByRole('menu', { name: '节点-12 操作' })).toBeVisible();
  await expect(menu).toHaveCount(0);
});

test('SFTP bottom dock clamps at 1024x640 and SFTP/Monitor follow tab switch to local PowerShell', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 640 });
  await page.evaluate(() => {
    localStorage.setItem('orbit-sftp-dock', 'bottom');
    localStorage.setItem('orbit-sftp-bottom-height', '540');
  });
  await page.reload();
  await page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' }).click();
  await page.getByRole('button', { name: '文件', exact: true }).click();
  const sftpBox = (await page.locator('.files.bottom-dock').boundingBox())!;
  const wsBox = (await page.locator('.workspace').boundingBox())!;
  expect(sftpBox.height).toBeLessThanOrEqual(360);
  expect(wsBox.height).toBeGreaterThanOrEqual(180);
  expect((await page.locator('.file-list').boundingBox())!.height).toBeGreaterThan(20);

  await page.getByRole('button', { name: '监控', exact: true }).click();
  await page.getByLabel('新增', { exact: true }).click();
  await page.locator('.new-menu').getByRole('button', { name: '本地终端', exact: true }).click();
  await expect(page.locator('.files.bottom-dock:visible')).toHaveCount(0);
  await expect(page.locator('.monitor-panel:visible')).toHaveCount(0);
  const localMonitorCalls = await page.evaluate(() => (window as any).calls.filter((c: any) => c.command === 'request' && String(c.args?.action).startsWith('monitor.') && c.args?.args?.server_id === '__local__').length);
  expect(localMonitorCalls).toBe(0);
});

test('AI width persists across tabs, monitor command column stays readable at 1024x640, and sidebar drag throttles PTY resize', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 640 });
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__, original = internals.invoke;
    internals.invoke = (command: string, args: any, options: unknown) => {
      if (command === 'request' && args?.action === 'monitor.stats') {
        return Promise.resolve({ cpu_usage: 12, mem_percent: 40, disk_percent: 30, mem_used_mb: 1000, mem_total_mb: 2500, disk_used: '10G', disk_total: '30G', uptime: '1d', load_avg: '0.1', net_rx_bytes: 100, net_tx_bytes: 200, net_interface: 'eth0' });
      }
      if (command === 'request' && args?.action === 'monitor.processes') {
        return Promise.resolve([{ pid: 123, user: 'root', cpu: 1.5, mem: 2.0, rss: 4096, stat: 'S', command: '/usr/sbin/nginx -g daemon off;' }]);
      }
      if (command === 'request' && args?.action === 'monitor.ports') return Promise.resolve([]);
      return original(command, args, options);
    };
  });
  await page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' }).click();
  await expect(page.getByText('已连接', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'AI', exact: true }).click();
  const resizer = page.getByRole('separator', { name: '调整 AI 面板宽度' });
  await resizer.press('ArrowLeft');
  await expect.poll(() => page.evaluate(() => Number(localStorage.getItem('orbit-ai-width')))).toBe(440);
  await page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' }).click();
  await page.getByRole('button', { name: 'AI', exact: true }).click();
  expect((await page.locator('.ai-panel:visible').boundingBox())!.width).toBeCloseTo(440, 0);

  await page.getByRole('button', { name: '监控', exact: true }).click();
  await page.getByRole('tab', { name: /进程/ }).click();
  const cmdWidth = (await page.locator('.process-table th').nth(6).boundingBox())!.width;
  expect(cmdWidth).toBeGreaterThanOrEqual(180);

  await page.getByRole('button', { name: '返回终端' }).click();
  await page.waitForTimeout(200);
  const beforeResize = await page.evaluate(() => (window as any).calls.filter((c: any) => c.command === 'resize').length);
  const sideResizer = page.getByRole('separator', { name: '调整资产栏宽度' });
  const sb = (await sideResizer.boundingBox())!;
  await page.mouse.move(sb.x + sb.width / 2, sb.y + 80);
  await page.mouse.down();
  for (let i = 1; i <= 8; i++) await page.mouse.move(sb.x + sb.width / 2 + i * 12, sb.y + 80);
  await page.mouse.up();
  await page.waitForTimeout(200);
  const deltaResize = await page.evaluate(b => (window as any).calls.filter((c: any) => c.command === 'resize').length - b, beforeResize);
  expect(deltaResize).toBeLessThanOrEqual(3);
});

test('Agent approval modal refreshes on window focus and submits gateway_approve', async ({ page }) => {
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__, original = internals.invoke;
    let pending = false;
    (window as any).__triggerPendingAgent = () => { pending = true; };
    internals.invoke = (command: string, args: any, options: unknown) => {
      if (command === 'gateway_snapshot') {
        return Promise.resolve({
          enabled: true,
          redactSecrets: true,
          exposed: [],
          approvals: pending ? [{ requestId: 'req-1', kind: 'admission', agentName: 'Codex', serverId: null, command: '' }] : [],
          sessions: [],
          audit: [],
        });
      }
      if (command === 'gateway_approve') {
        (window as any).calls.push({ command, args });
        pending = false;
        return Promise.resolve(null);
      }
      return original(command, args, options);
    };
  });

  await page.getByLabel('工作区操作').click();
  await page.getByRole('button', { name: 'Agent', exact: true }).click();
  await expect(page.getByRole('dialog', { name: 'Agent 授权请求' })).toHaveCount(0);
  await page.evaluate(() => {
    (window as any).__triggerPendingAgent();
    window.dispatchEvent(new Event('focus'));
  });
  const dialog = page.getByRole('dialog', { name: 'Agent 授权请求' });
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText('允许客户端连接？');
  await dialog.getByRole('button', { name: '批准' }).click();
  await expect(dialog).toHaveCount(0);
  const approveCall = await page.evaluate(() => (window as any).calls.find((c: any) => c.command === 'gateway_approve'));
  expect(approveCall.args).toEqual({ id: 'req-1', approved: true });
});

test('server dialog creates and persists tags, and agent panel batch-exposes by tag', async ({ page }) => {
  await page.evaluate(() => {
    const state: any = {
      servers: [
        { id: 's-1', name: '测试节点A', host: '10.0.1.1', port: 22, username: 'dev', auth_type: 'password', jump_server_id: '', folder_id: 'f-1' },
        { id: 's-2', name: '测试节点B', host: '10.0.1.2', port: 22, username: 'dev', auth_type: 'password', jump_server_id: '', folder_id: 'f-1' },
        { id: 's-3', name: '生产核心', host: '10.0.2.1', port: 22, username: 'ops', auth_type: 'password', jump_server_id: '', folder_id: null },
      ],
      org: {
        folders: [{ id: 'f-1', name: '测试集群', parent_id: null, sort_order: 0 }],
        tags: [{ id: 't-prod', name: '生产主机' }],
        tag_links: [{ server_id: 's-3', tag_id: 't-prod' }],
      },
      exposed: [] as string[],
      seq: 1,
    };
    (window as any).__tagTestState = state;
    const internals = (window as any).__TAURI_INTERNALS__;
    const original = internals.invoke;
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'servers') return state.servers;
      if (command === 'add_server') {
        const id = `s-new-${state.seq++}`;
        state.servers.push({ ...args.input, id });
        return id;
      }
      if (command === 'gateway_snapshot') {
        return { enabled: true, redactSecrets: true, exposed: [...state.exposed], approvals: [], sessions: [], audit: [] };
      }
      if (command === 'gateway_expose') {
        state.exposed = args.enabled
          ? Array.from(new Set([...state.exposed, args.id]))
          : state.exposed.filter((id: string) => id !== args.id);
        return null;
      }
      if (command === 'gateway_expose_batch') {
        state.exposed = args.enabled
          ? Array.from(new Set([...state.exposed, ...args.ids]))
          : state.exposed.filter((id: string) => !args.ids.includes(id));
        return null;
      }
      if (command === 'request') {
        if (args.action === 'organization.list') return JSON.parse(JSON.stringify(state.org));
        if (args.action === 'credentials.list') return [];
        if (args.action === 'tag.create') {
          const tag = { id: `t-${state.seq++}`, name: args.args.name.trim() };
          state.org.tags.push(tag);
          return tag;
        }
        if (args.action === 'server.tags') {
          state.org.tag_links = state.org.tag_links.filter((l: any) => l.server_id !== args.args.id);
          for (const tid of args.args.tag_ids) {
            state.org.tag_links.push({ server_id: args.args.id, tag_id: tid });
          }
          return null;
        }
        if (args.action === 'server.batch_tags') {
          const { server_ids, add_tag_ids = [], remove_tag_ids = [] } = args.args;
          for (const sid of server_ids) {
            state.org.tag_links = state.org.tag_links.filter((l: any) => !(l.server_id === sid && remove_tag_ids.includes(l.tag_id)));
            for (const tid of add_tag_ids) {
              if (!state.org.tag_links.some((l: any) => l.server_id === sid && l.tag_id === tid)) {
                state.org.tag_links.push({ server_id: sid, tag_id: tid });
              }
            }
          }
          return { updated: server_ids.length };
        }
        if (args.action === 'server.update') return null;
      }
      return original(command, args, options);
    };
  });

  await page.getByLabel('资产与凭据管理').click();
  const manager = page.getByRole('dialog', { name: '资产管理' });
  await manager.getByRole('button', { name: '全选当前筛选' }).click();
  await manager.getByLabel('按目录筛选').selectOption('f-1');
  await manager.getByRole('button', { name: '取消全选' }).click();
  await manager.getByRole('button', { name: '全选当前筛选' }).click();
  await manager.getByLabel('快速新建标签').fill('测试主机');
  await manager.getByRole('button', { name: '新建并选中' }).click();
  await expect(manager.getByRole('button', { name: '✓ 测试主机' })).toBeVisible();
  await manager.getByRole('button', { name: '批量添加标签 (2)' }).click();
  await expect(manager).toContainText('已为 2 台主机添加 1 个标签');
  await manager.getByRole('button', { name: '关闭' }).click();

  await page.getByLabel('工作区操作').click();
  await page.locator('.workspace-menu').getByRole('button', { name: 'Agent', exact: true }).click();
  await page.getByRole('button', { name: /服务器暴露/ }).click();
  await expect(page.getByRole('button', { name: '测试主机 (0/2)' })).toBeVisible();
  await page.getByRole('button', { name: '测试主机 (0/2)' }).click();
  await expect(page.getByText('当前 2 台 · 已开放 0 台')).toBeVisible();
  await page.getByRole('button', { name: '开放「测试主机」' }).click();
  await expect(page.getByText('当前 2 台 · 已开放 2 台')).toBeVisible();
  await expect.poll(() => page.evaluate(() => (window as any).__tagTestState.exposed.slice().sort())).toEqual(['s-1', 's-2']);
  await page.getByRole('button', { name: '撤销「测试主机」' }).click();
  await expect(page.getByText('当前 2 台 · 已开放 0 台')).toBeVisible();
});

test('xshell import sends custom tagNames and folder context menu tags subtree', async ({ page }) => {
  await page.evaluate(() => {
    const state: any = {
      servers: [
        { id: 's-1', name: '子目录主机', host: '10.0.5.1', port: 22, username: 'root', auth_type: 'password', jump_server_id: '', folder_id: 'f-child' },
      ],
      org: {
        folders: [
          { id: 'f-root', name: '导入根目录', parent_id: null, sort_order: 0 },
          { id: 'f-child', name: '测试环境', parent_id: 'f-root', sort_order: 0 },
        ],
        tags: [{ id: 't-1', name: '测试主机' }],
        tag_links: [],
      },
      lastImportInput: null as any,
      lastBatchTags: null as any,
    };
    (window as any).__importTagState = state;
    const internals = (window as any).__TAURI_INTERNALS__;
    const original = internals.invoke;
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'servers') return state.servers;
      if (command === 'request') {
        if (args.action === 'organization.list') return JSON.parse(JSON.stringify(state.org));
        if (args.action === 'xshell.preview') {
          return {
            sourcePath: 'C:/Sessions',
            warnings: [],
            candidates: [{ candidateKey: 'c1', alias: 'app-test-1', host: '10.0.9.1', port: 22, username: 'root', authType: 'password', status: 'new', defaultSelected: true, warnings: [] }],
          };
        }
        if (args.action === 'xshell.apply') {
          state.lastImportInput = args.args.input;
          return { importedCount: 1, updatedCount: 0, skippedCount: 0 };
        }
        if (args.action === 'server.batch_tags') {
          state.lastBatchTags = args.args;
          return { updated: args.args.server_ids.length };
        }
      }
      return original(command, args, options);
    };
  });

  await page.getByRole('button', { name: '导入 Xshell / SSH' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog.getByText('app-test-1')).toBeVisible();
  await dialog.getByLabel('导入附加标签').fill('测试主机');
  await dialog.getByRole('button', { name: '添加标签' }).click();
  await dialog.getByRole('button', { name: '开始导入 (1)' }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__importTagState.lastImportInput?.tagNames)).toEqual(['xshell', '测试主机']);
  await dialog.getByRole('button', { name: '关闭', exact: true }).click();

  await page.getByLabel('新增', { exact: true }).click();
  await page.locator('.new-menu').getByRole('button', { name: '添加服务器', exact: true }).click();
  const srvDialog = page.getByRole('dialog');
  await srvDialog.getByRole('button', { name: '测试主机' }).click();
  await expect(srvDialog.getByRole('button', { name: '✓ 测试主机' })).toBeVisible();
  await srvDialog.getByRole('button', { name: '取消' }).click();

  const rootFolder = page.locator('.asset-folder > .asset-row').filter({ hasText: '导入根目录' });
  await rootFolder.click({ button: 'right' });
  const menu = page.getByRole('menu', { name: '导入根目录 批量操作' });
  await expect(menu).toBeVisible();
  await menu.getByRole('menuitem', { name: '测试主机 (0/1)' }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__importTagState.lastBatchTags)).toEqual({
    server_ids: ['s-1'],
    add_tag_ids: ['t-1'],
    remove_tag_ids: [],
  });
});

test('server tree renders under 全部服务器, 最近连接, and tag root nodes', async ({ page }) => {
  await page.evaluate(() => {
    const servers = [
      { id: 's-folder', name: '目录内主机', host: '10.0.1.10', port: 22, username: 'root', auth_type: 'password', jump_server_id: '', folder_id: 'f-root', last_connected_at: '2026-12-20T10:00:00Z' },
      { id: 's-root', name: '未分类主机', host: '10.0.1.20', port: 22, username: 'root', auth_type: 'password', jump_server_id: '', folder_id: null },
    ];
    const org = {
      folders: [{ id: 'f-root', name: '核心环境', parent_id: null, sort_order: 0 }],
      tags: [{ id: 't-prod', name: '生产' }],
      tag_links: [{ server_id: 's-folder', tag_id: 't-prod' }],
    };
    const internals = (window as any).__TAURI_INTERNALS__;
    const original = internals.invoke;
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'servers') return servers;
      if (command === 'request' && args.action === 'organization.list') return org;
      return original(command, args, options);
    };
  });

  await page.getByLabel('资产与凭据管理').click();
  await page.getByRole('dialog', { name: '资产管理' }).getByRole('button', { name: '关闭' }).click();

  const recentRoot = page.locator('.asset-tree-root').filter({ has: page.locator('> .asset-row', { hasText: '最近连接' }) });
  const allRoot = page.locator('.asset-tree-root').filter({ has: page.locator('> .asset-row', { hasText: '全部服务器' }) });
  const tagRoot = page.locator('.asset-tree-root').filter({ has: page.locator('> .asset-row', { hasText: '生产' }) });

  await expect(allRoot.locator('> .asset-row')).toHaveAttribute('aria-expanded', 'true');
  await expect(allRoot.locator('> .folder-children')).toContainText('核心环境');
  await expect(allRoot.locator('> .folder-children')).toContainText('未分类主机');
  await expect(recentRoot.locator('> .folder-children')).toHaveCount(0);

  await recentRoot.locator('> .asset-row').click();
  await expect(recentRoot.locator('> .asset-row')).toHaveAttribute('aria-expanded', 'true');
  await expect(recentRoot.locator('> .folder-children')).toContainText('目录内主机');
  await expect(allRoot.locator('> .folder-children')).toHaveCount(0);

  await allRoot.locator('> .asset-row').click();
  await expect(allRoot.locator('> .asset-row')).toHaveAttribute('aria-expanded', 'true');
  await expect(allRoot.locator('> .folder-children')).toContainText('核心环境');
  await expect(allRoot.locator('> .folder-children')).toContainText('未分类主机');

  await allRoot.locator('> .asset-row').click();
  await expect(allRoot.locator('> .asset-row')).toHaveAttribute('aria-expanded', 'false');
  await expect(allRoot.locator('> .folder-children')).toHaveCount(0);

  await allRoot.locator('> .asset-row').click();
  await expect(allRoot.locator('> .asset-row')).toHaveAttribute('aria-expanded', 'true');
  await expect(allRoot.locator('> .folder-children')).toContainText('核心环境');

  await tagRoot.locator('> .asset-row').click();
  await expect(tagRoot.locator('> .asset-row')).toHaveAttribute('aria-expanded', 'true');
  await expect(tagRoot.locator('> .folder-children')).toContainText('目录内主机');
  await expect(recentRoot.locator('> .folder-children')).toHaveCount(0);
  await expect(allRoot.locator('> .folder-children')).toHaveCount(0);
});

test('sidebar creates folder with parent selection and AssetManager uses tabbed folder tree', async ({ page }) => {
  await page.evaluate(() => {
    const state: any = {
      org: {
        folders: [
          { id: 'f-root', name: '生产集群', parent_id: null, sort_order: 0 },
          { id: 'f-child', name: '华东区', parent_id: 'f-root', sort_order: 0 },
        ],
        tags: [{ id: 't-1', name: '核心' }],
        tag_links: [],
      },
      createdFolders: [] as any[],
    };
    (window as any).__folderTestState = state;
    const internals = (window as any).__TAURI_INTERNALS__;
    const original = internals.invoke;
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'request') {
        if (args.action === 'organization.list') return JSON.parse(JSON.stringify(state.org));
        if (args.action === 'folder.create') {
          state.createdFolders.push(args.args.input);
          state.org.folders.push({
            id: `f-new-${state.createdFolders.length}`,
            name: args.args.input.name,
            parent_id: args.args.input.parent_id,
            sort_order: 0,
          });
          return { id: `f-new-${state.createdFolders.length}` };
        }
      }
      return original(command, args, options);
    };
  });

  await page.getByLabel('资产与凭据管理').click();
  await page.getByRole('dialog', { name: '资产管理' }).getByRole('button', { name: '关闭' }).click();

  await page.getByLabel('新建目录', { exact: true }).click();
  const folderModal = page.getByRole('dialog', { name: '新建目录' });
  await folderModal.getByLabel('目录名称').fill('支付节点');
  await folderModal.getByLabel('上级目录').selectOption('f-root');
  await folderModal.getByRole('button', { name: '创建', exact: true }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__folderTestState.createdFolders)).toEqual([
    { name: '支付节点', parent_id: 'f-root' },
  ]);

  await page.getByLabel('管理标签', { exact: true }).click();
  const manager = page.getByRole('dialog', { name: '资产管理' });
  await expect(manager.getByRole('tab', { name: /标签管理/ })).toHaveAttribute('aria-selected', 'true');

  await manager.getByRole('tab', { name: /目录树/ }).click();
  const childRow = manager.locator('.folder-tree-row').filter({ hasText: '华东区' });
  await expect(childRow).toBeVisible();
  await childRow.getByRole('button', { name: '+ 子目录' }).click();
  await expect(manager.getByLabel('上级目录')).toHaveValue('f-child');
});

test('broadcast textarea wraps and auto-expands without pushing toolbar or statusbar out of viewport', async ({ page }) => {
  await page.getByRole('button', { name: '本地终端' }).click();
  await page.getByRole('button', { name: '群发命令', exact: true }).click();

  const textarea = page.getByLabel('群发命令输入');
  const initialBox = await textarea.boundingBox();
  expect(initialBox).not.toBeNull();

  await textarea.fill('echo line1');
  await textarea.press('Shift+Enter');
  await textarea.type('echo line2');
  await textarea.press('Shift+Enter');
  await textarea.type('echo line3');
  await textarea.press('Shift+Enter');
  await textarea.type('echo line4');

  const expandedBox = await textarea.boundingBox();
  expect(expandedBox!.height).toBeGreaterThan(initialBox!.height + 24);

  const viewportHeight = page.viewportSize()!.height;
  const toolbarBox = await page.locator('.global-toolbar').boundingBox();
  const statusBox = await page.locator('.statusbar').boundingBox();
  expect(toolbarBox!.y).toBe(0);
  expect(statusBox!.y + statusBox!.height).toBeLessThanOrEqual(viewportHeight + 1);
});

test('double-clicking topbar spacer requests window toggle maximize', async ({ page }) => {
  await page.evaluate(() => {
    (window as any).__maximizeCalls = 0;
    const internals = (window as any).__TAURI_INTERNALS__;
    internals.metadata = { ...(internals.metadata || {}), currentWindow: { label: 'main' } };
    const original = internals.invoke;
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'plugin:window|toggle_maximize') {
        (window as any).__maximizeCalls += 1;
        return null;
      }
      return original(command, args, options);
    };
  });

  await page.locator('.topbar-spacer').dblclick();
  await expect.poll(() => page.evaluate(() => (window as any).__maximizeCalls)).toBe(1);
});

test('connection test passes id on edit for SSH and database dialogs', async ({ page }) => {
  await page.evaluate(() => {
    const state = { sshTest: null as any, dbTest: null as any };
    (window as any).__connTestState = state;
    const internals = (window as any).__TAURI_INTERNALS__;
    const original = internals.invoke;
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'request' && args.action === 'server.test_input') {
        state.sshTest = args.args;
        return { ok: true };
      }
      if (command === 'request' && args.action === 'database.test_input') {
        state.dbTest = args.args;
        return { ok: true, code: 'ok', message: '数据库连接成功', artifact_path: null };
      }
      return original(command, args, options);
    };
  });

  const server = page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' });
  await server.click({ button: 'right' });
  await page.getByRole('menuitem', { name: '编辑连接' }).click();
  await page.getByRole('button', { name: '测试连接' }).click();
  await expect(page.getByRole('dialog').getByText('连接成功')).toBeVisible();
  expect(await page.evaluate(() => (window as any).__connTestState.sshTest?.id)).toBe('server-1');
  expect(await page.evaluate(() => (window as any).__connTestState.sshTest?.input?.password)).toBeNull();
  await page.getByRole('button', { name: '取消', exact: true }).click();

  await page.getByRole('button', { name: '管理数据库', exact: true }).click();
  const panel = page.locator('.database-panel:visible');
  await panel.getByLabel('数据库连接', { exact: true }).selectOption('db-1');
  await panel.getByRole('button', { name: '编辑连接' }).click();
  await page.getByRole('dialog', { name: '数据库连接' }).getByRole('button', { name: '测试连接' }).click();
  await expect(page.getByRole('dialog', { name: '数据库连接' }).getByText('数据库连接成功')).toBeVisible();
  expect(await page.evaluate(() => (window as any).__connTestState.dbTest?.id)).toBe('db-1');
  expect(await page.evaluate(() => (window as any).__connTestState.dbTest?.input?.password)).toBeNull();
});

test('database accordion collapses open table fields without re-querying and supports 5 studio views', async ({ page }) => {
  await page.evaluate(() => {
    const state = { queries: [] as any[], exported: null as any };
    (window as any).__dbStudioState = state;
    const schema = {
      connection_id: 'db-1',
      engine: 'mysql',
      tables: [
        {
          name: 'users',
          columns: [
            { name: 'id', db_type: 'bigint', nullable: false, primary_key: true, auto_generated: true },
            { name: 'username', db_type: 'varchar(64)', nullable: false, primary_key: false, auto_generated: false },
          ],
        },
        {
          name: 'orders',
          columns: [
            { name: 'id', db_type: 'bigint', nullable: false, primary_key: true, auto_generated: true },
            { name: 'user_id', db_type: 'bigint', nullable: false, primary_key: false, auto_generated: false },
          ],
        },
      ],
    };
    const internals = (window as any).__TAURI_INTERNALS__;
    const original = internals.invoke;
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'plugin:dialog|save') return 'C:\\exports\\users-schema.sql';
      if (command === 'request') {
        if (args.action === 'database.schema') return schema;
        if (args.action === 'database.export_table') { state.exported = args.args; return true; }
        if (args.action === 'database.query') {
          const sql = args.args.input.sql;
          state.queries.push(args.args);
          if (sql.includes('KEY_COLUMN_USAGE')) {
            return { columns: ['TABLE_NAME', 'COLUMN_NAME', 'REFERENCED_TABLE_NAME', 'REFERENCED_COLUMN_NAME'], rows: [['orders', 'user_id', 'users', 'id']], affected_rows: 0, elapsed_ms: 1, message: 'OK' };
          }
          if (sql.startsWith('SHOW INDEX')) {
            return { columns: ['Key_name', 'Non_unique', 'Seq_in_index', 'Column_name', 'Index_type'], rows: [['PRIMARY', '0', '1', 'id', 'BTREE'], ['idx_user', '1', '1', 'username', 'BTREE']], affected_rows: 0, elapsed_ms: 1, message: 'OK' };
          }
          if (sql.startsWith('UPDATE ') || sql.startsWith('CREATE ') || sql.startsWith('DROP ')) {
            return { columns: [], rows: [], affected_rows: 1, elapsed_ms: 2, message: 'OK' };
          }
          return { columns: ['id', 'username'], rows: [['1', 'alice']], affected_rows: 0, elapsed_ms: 2, message: 'OK' };
        }
      }
      return original(command, args, options);
    };
  });

  await page.getByRole('button', { name: '管理数据库', exact: true }).click();
  const panel = page.locator('.database-panel:visible');
  await panel.getByLabel('数据库连接', { exact: true }).selectOption('db-1');

  const usersSummary = panel.locator('summary').filter({ hasText: 'users' });
  await usersSummary.click();
  await expect(panel.locator('.schema-column').filter({ hasText: 'username' })).toBeVisible();
  await expect(panel.getByRole('cell', { name: 'alice' })).toBeVisible();
  const countAfterOpen = await page.evaluate(() => (window as any).__dbStudioState.queries.length);

  await usersSummary.click();
  await expect(panel.locator('.schema-column').filter({ hasText: 'username' })).toHaveCount(0);
  expect(await page.evaluate(() => (window as any).__dbStudioState.queries.length)).toBe(countAfterOpen);

  await usersSummary.click();
  await expect(panel.locator('.schema-column').filter({ hasText: 'username' })).toBeVisible();
  expect(await page.evaluate(() => (window as any).__dbStudioState.queries.length)).toBe(countAfterOpen);

  await panel.getByLabel('只读模式').uncheck();
  await panel.getByRole('cell', { name: 'alice' }).dblclick();
  await panel.locator('.db-inline-editor input').fill('bob');
  await panel.locator('.db-inline-editor input').press('Enter');
  await panel.getByRole('button', { name: '提交修改' }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__dbStudioState.queries.some((q: any) => q.input.sql.startsWith('UPDATE ') && q.input.single_row_write === true))).toBe(true);

  await panel.getByRole('button', { name: '对象', exact: true }).click();
  await expect(panel.getByRole('button', { name: '▦ orders' })).toBeVisible();

  await panel.getByRole('tablist', { name: '数据库视图' }).getByRole('button', { name: '结构与索引', exact: true }).click();
  await expect(panel.getByText('idx_user')).toBeVisible();
  await panel.getByRole('button', { name: '导出表结构 SQL' }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__dbStudioState.exported?.table)).toBe('users');

  await panel.getByRole('button', { name: 'ER 图', exact: true }).click();
  await expect(panel.getByText('1 条外键关联')).toBeVisible();
  await expect(panel.locator('.db-er-card')).toHaveCount(2);

  await usersSummary.click({ button: 'right' });
  await page.getByRole('menuitem', { name: '生成 SELECT 查询' }).click();
  await expect(panel.getByLabel('SQL', { exact: true })).toHaveValue(/SELECT \* FROM `users`/);
});

test('global context menus, multiline paste guard, traffic statusbar, and plugin center popover work', async ({ page }) => {
  await page.evaluate(() => {
    const state = { exposed: [] as string[], trafficCalls: 0 };
    (window as any).__parityState = state;
    const internals = (window as any).__TAURI_INTERNALS__;
    const original = internals.invoke;
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'request' && args.action === 'ssh.traffic') {
        state.trafficCalls += 1;
        return { read: 2048, written: 1024 };
      }
      if (command === 'request' && args.action === 'database.list') {
        return [{ id: 'db-1', name: '测试数据库', engine: 'mysql', group_name: '核心', host: 'localhost', port: 3306, username: 'test', database_name: 'test' }];
      }
      if (command === 'gateway_snapshot') return { enabled: true, exposed: state.exposed, approvals: [], sessions: [], audit: [] };
      if (command === 'gateway_expose') {
        if (args.enabled) state.exposed = [args.id];
        else state.exposed = state.exposed.filter(id => id !== args.id);
        return null;
      }
      return original(command, args, options);
    };
  });

  const server = page.getByRole('button', { name: '开发服务器 dev@10.0.0.10' });
  await server.click({ button: 'right' });
  await page.getByRole('menuitem', { name: '编辑连接' }).click();
  await page.getByLabel('允许 AI Agent 使用此服务器').check();
  await expect.poll(() => page.evaluate(() => (window as any).__parityState.exposed)).toEqual(['server-1']);
  await page.getByRole('button', { name: '取消', exact: true }).click();

  await server.click();
  await expect(page.locator('.status-traffic')).toContainText('↑ 1.0K');
  await expect(page.locator('.status-traffic')).toContainText('↓ 2.0K');

  await page.locator('.terminal.xterm').click({ button: 'right' });
  await expect(page.getByRole('menu', { name: '终端操作' })).toBeVisible();
  await page.keyboard.press('Escape');

  await page.locator('.tab').first().click({ button: 'right' });
  await expect(page.getByRole('menu', { name: /标签操作/ })).toBeVisible();
  await page.keyboard.press('Escape');

  await page.getByRole('button', { name: '文件', exact: true }).click();
  await page.locator('.file-row').first().click({ button: 'right' });
  await expect(page.getByRole('menu', { name: 'projects 操作' })).toBeVisible();
  await page.getByRole('menuitem', { name: '在终端中 cd 到此目录' }).click();

  await page.getByRole('button', { name: '插件扩展中心' }).click();
  await expect(page.getByRole('dialog', { name: '插件扩展中心' })).toBeVisible();
  await expect(page.getByRole('button', { name: '前往安装官方插件' })).toBeVisible();
});

test('agent panel configures kubernetes capability boundaries and high-risk one-time approval', async ({ page }) => {
  await page.evaluate(() => {
    const state = { saved: null as any, approved: null as any, approvals: [{ requestId: 'hr-1', kind: 'high_risk', agentName: 'Claude', serverId: 'plugin:com.orbit.k8s:cls-prod', targetName: '生产集群', command: 'orbit_k8s_delete @ 生产集群 · ns=app-web · kind=pod · name=web-0' }] };
    (window as any).__k8sState = state;
    const internals = (window as any).__TAURI_INTERNALS__;
    const original = internals.invoke;
    internals.invoke = async (command: string, args: any, options: unknown) => {
      if (command === 'gateway_snapshot') {
        return { enabled: true, redactSecrets: true, exposed: [], approvals: state.approvals, sessions: [], audit: [] };
      }
      if (command === 'gateway_approve') {
        state.approved = args;
        state.approvals = [];
        return null;
      }
      if (command === 'gateway_save_plugin_policy') {
        state.saved = args.policy;
        return {
          ...args.policy,
          disabledTools: [],
          enabledTools: [],
          effectiveEnabledTools: args.policy.enabledTools,
          updatedAt: '2026-12-22T00:00:00Z',
        };
      }
      if (command === 'request' && args.action === 'plugins.agent_overview') {
        return {
          plugins: [{
            pluginId: 'com.orbit.k8s',
            pluginName: 'Kubernetes 集群与 AI 运维',
            enabled: true,
            aiPolicy: { targetLabel: 'K8s 集群', scopeLabel: 'Namespace' },
            tools: [
              { id: 'k8s.get', mcpName: 'orbit_k8s_get', title: '查询 K8s 资源', description: 'get', mode: 'read', defaultEnabled: true, isListTargets: false },
              { id: 'k8s.exec', mcpName: 'orbit_k8s_exec', title: 'Pod 容器诊断命令', description: 'exec', mode: 'high_risk', defaultEnabled: false, isListTargets: false },
            ],
            targets: [{
              target: { id: 'cls-prod', name: '生产集群', subtitle: 'ssh: bastion-01', knownScopes: ['default', 'app-web', 'kube-system'] },
              policy: {
                pluginId: 'com.orbit.k8s',
                targetId: 'cls-prod',
                enabled: false,
                accessMode: 'read_only',
                allowedScopes: ['default'],
                deniedScopes: ['kube-system'],
                deniedReadResources: ['secret'],
                deniedWriteResources: ['secret', 'node'],
                effectiveEnabledTools: ['orbit_k8s_get'],
              },
            }],
          }],
        };
      }
      return original(command, args, options);
    };
  });

  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  const approvalDialog = page.getByRole('dialog', { name: 'Agent 授权请求' });
  await expect(approvalDialog).toContainText('仅本次生效');
  await approvalDialog.getByRole('button', { name: '仅允许本次执行' }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__k8sState.approved)).toEqual({ id: 'hr-1', approved: true });

  await page.getByLabel('工作区操作').click();
  await page.getByRole('button', { name: 'Agent', exact: true }).click();
  await page.getByRole('button', { name: /插件能力边界/ }).click();

  await expect(page.getByText('Kubernetes 集群与 AI 运维 (com.orbit.k8s)')).toBeVisible();
  await expect(page.getByText('生产集群')).toBeVisible();
  await page.getByRole('button', { name: '配置', exact: true }).click();
  await expect(page.getByLabel('[高危·逐次] Pod 容器诊断命令 (orbit_k8s_exec)')).not.toBeChecked();
  await expect(page.getByLabel('禁止读取 Secret')).toBeChecked();
  await page.getByLabel('开放给 AI').check();
  await page.getByLabel('生产集群 访问模式').selectOption('write_with_approval');
  await page.getByLabel('生产集群 允许的 Namespace').fill('app-web, staging-*');
  await page.getByRole('button', { name: '保存策略' }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__k8sState.saved)).toMatchObject({
    pluginId: 'com.orbit.k8s',
    targetId: 'cls-prod',
    enabled: true,
    accessMode: 'write_with_approval',
    allowedScopes: ['app-web', 'staging-*'],
    deniedReadResources: ['secret'],
  });
  await page.getByRole('button', { name: '← 返回插件能力边界' }).click();
  await expect(page.getByText('Kubernetes 集群与 AI 运维 (com.orbit.k8s)')).toBeVisible();
  await page.getByRole('button', { name: '← 返回 Agent' }).click();
  await expect(page.getByRole('heading', { name: 'Agent 授权与活动' })).toBeVisible();
});

test('keyword highlights include expanded defaults, validate custom regex, and restore defaults while preserving custom rules', async ({ page }) => {
  await page.getByLabel('设置', { exact: true }).click();
  const dialog = page.getByRole('dialog', { name: '设置' });
  await dialog.getByRole('button', { name: '关键词高亮', exact: true }).click();

  await expect(dialog.getByText('自定义关键词 (0)')).toBeVisible();
  await expect(dialog.getByText('默认关键词 (14)')).toBeVisible();

  const keywordValues = (scope: typeof dialog) => scope.locator('input[placeholder="关键词或正则表达式"]').evaluateAll(els => els.map(el => (el as HTMLInputElement).value));
  await expect.poll(() => keywordValues(dialog)).toContain('\\bINFO\\b');
  expect(await keywordValues(dialog)).toContain('\\b(?:\\d{1,3}\\.){3}\\d{1,3}\\b');

  // Add an invalid empty-matching regex and verify inline validation and save block
  await dialog.getByRole('button', { name: '添加关键词', exact: true }).click();
  await expect(dialog.getByText('自定义关键词 (1)')).toBeVisible();
  const customInput = dialog.locator('.keyword-group').first().locator('input[placeholder="关键词或正则表达式"]').first();
  await customInput.fill('ERROR|');
  await expect(dialog.locator('.keyword-inline-error')).toContainText('不能匹配空字符串');
  await dialog.getByRole('button', { name: '保存设置', exact: true }).click();
  await expect(dialog.locator('.error')).toContainText('不能匹配空字符串');

  // Replace with valid custom rule, save, and verify persistence after reload
  await customInput.fill('MY_DEPLOY_ERR');
  await dialog.getByRole('button', { name: '保存设置', exact: true }).click();
  await expect(dialog).toBeHidden();

  await page.reload();
  await page.getByLabel('设置', { exact: true }).click();
  const reloadedDialog = page.getByRole('dialog', { name: '设置' });
  await reloadedDialog.getByRole('button', { name: '关键词高亮', exact: true }).click();
  await expect(reloadedDialog.getByText('自定义关键词 (1)')).toBeVisible();
  await expect.poll(() => keywordValues(reloadedDialog)).toContain('MY_DEPLOY_ERR');

  // Delete the first default rule, restore defaults, and verify both default & custom rule remain
  await reloadedDialog.locator('.keyword-group').nth(1).getByRole('button', { name: '删除关键词', exact: true }).first().click();
  await expect.poll(() => keywordValues(reloadedDialog)).not.toContain('ERROR');
  await reloadedDialog.getByRole('button', { name: '恢复默认关键词', exact: true }).click();
  await expect.poll(() => keywordValues(reloadedDialog)).toContain('ERROR');
  expect(await keywordValues(reloadedDialog)).toContain('MY_DEPLOY_ERR');
});

test('plugin declarative highlights/snippets, direct settings jump, markdown drawer, and webview workspace tab bridge work end-to-end', async ({ page }) => {
  await page.route('http://orbit-plugin.localhost/**', route => route.fulfill({
    contentType: 'text/html; charset=utf-8',
    body: `<!doctype html><html><head><meta charset="utf-8"><script>
      (function(){
        const token = new URLSearchParams(location.search).get('__orbit_token') || '';
        const pending = new Map();
        let seq = 0;
        let currentTheme = {};
        window.addEventListener('message', e => {
          if (e.source !== window.parent || !e.data || !e.data.__orbitBridge || e.data.token !== token) return;
          if (e.data.kind === 'theme') {
            currentTheme = e.data.theme || {};
            document.getElementById('theme').textContent = currentTheme.colorScheme || 'none';
          }
          if (e.data.kind === 'resolve') {
            const entry = pending.get(e.data.id);
            if (!entry) return;
            pending.delete(e.data.id);
            if (e.data.ok) entry.resolve(e.data.payload);
            else entry.reject(new Error(String(e.data.payload)));
          }
        });
        window.orbit = {
          call: (method, params) => new Promise((resolve, reject) => {
            const id = 'r-' + (++seq);
            pending.set(id, { resolve, reject });
            window.parent.postMessage({ __orbitBridge: true, token, id, kind: 'rpc', method, params: params || {} }, '*');
          }),
          readClipboard: () => new Promise((resolve, reject) => {
            const id = 'p-' + (++seq);
            pending.set(id, { resolve, reject });
            window.parent.postMessage({ __orbitBridge: true, token, id, kind: 'clipboard_read' }, '*');
          }),
          getTheme: () => currentTheme,
        };
        window.addEventListener('DOMContentLoaded', async () => {
          window.parent.postMessage({ __orbitBridge: true, token, kind: 'ready' }, '*');
          const ping = await window.orbit.call('testing.ping', { from: 'win' });
          document.getElementById('rpc').textContent = ping.reply;
          try {
            await window.orbit.readClipboard();
            document.getElementById('perm').textContent = 'ALLOWED';
          } catch (err) {
            document.getElementById('perm').textContent = 'DENIED:' + err.message;
          }
        });
      })();
    </script></head><body><div id="theme"></div><div id="rpc"></div><div id="perm"></div></body></html>`,
  }));

  await page.evaluate(() => {
    const state = {
      k8sEnabled: true,
      testingEnabled: true,
      calls: [] as { pluginId: string; method: string; params: Record<string, unknown> }[],
    };
    (window as any).__pluginEco = state;
    const makeCatalog = () => ({
      pluginsDir: 'C:/plugins',
      installed: [
        {
          id: 'com.orbit.k8s',
          path: 'C:/plugins/com.orbit.k8s',
          enabled: state.k8sEnabled,
          pinned: true,
          pinOrder: 1,
          config: {},
          configuredSecrets: [],
          manifest: {
            apiVersion: 'orbit.plugin/v1',
            id: 'com.orbit.k8s',
            name: 'K8s 运维',
            version: '1.0.1',
            author: 'Hostwren',
            description: 'K8s 插件',
            runtime: { type: 'process', command: 'python', args: ['bin/main.py'], timeoutMs: 30000 },
            configSchema: [],
            secrets: [],
            permissions: ['panel.render'],
            contributes: {
              panels: [{ id: 'k8s-console', title: 'Kubernetes', icon: 'cube.transparent', location: 'right_dock', scope: 'any' }],
              highlights: [{ id: 'k8s-err', pattern: 'CrashLoopBackOff', colorHex: '#ff453a' }],
              snippets: [{ name: '查看异常 Pod', command: 'kubectl get pods -A', description: '列出异常 Pod', tags: ['k8s'] }],
            },
          },
        },
        {
          id: 'com.orbit.testing',
          path: 'C:/plugins/com.orbit.testing',
          enabled: state.testingEnabled,
          pinned: false,
          pinOrder: 0,
          config: {},
          configuredSecrets: [],
          manifest: {
            apiVersion: 'orbit.plugin/v1.1',
            id: 'com.orbit.testing',
            name: '接口与功能测试工作台',
            version: '0.1.0',
            author: 'Hostwren',
            description: '无限画布测试工作台',
            runtime: { type: 'process', lifecycle: 'daemon', command: 'bin/orbit-testing-engine', args: [], timeoutMs: 60000 },
            configSchema: [],
            secrets: [],
            permissions: ['panel.render', 'clipboard.write'],
            contributes: {
              panels: [{ id: 'testing-workbench', title: '测试工作台', icon: 'flask', location: 'workspace_tab', renderer: 'webview', entry: 'ui/index.html', scope: 'any' }],
              highlights: [],
              snippets: [],
            },
          },
        },
      ],
    });
    const orig = (window as any).__TAURI_INTERNALS__.invoke;
    (window as any).__TAURI_INTERNALS__.invoke = async (command: string, args: any, options: any) => {
      if (command === 'request') {
        const params = args.args || {};
        if (args.action === 'plugins.list') return makeCatalog();
        if (args.action === 'plugins.set_state') {
          if (params.plugin_id === 'com.orbit.testing') state.testingEnabled = params.enabled;
          if (params.plugin_id === 'com.orbit.k8s') state.k8sEnabled = params.enabled;
          return makeCatalog();
        }
        if (args.action === 'plugins.call') {
          state.calls.push({ pluginId: params.plugin_id, method: params.method, params: params.params });
          if (params.plugin_id === 'com.orbit.k8s' && params.method === 'panel.render') {
            return {
              result: {
                title: 'Kubernetes',
                blocks: [{ type: 'markdown', content: '### 集群概览\n\n- 状态正常\n\n```bash\nkubectl get nodes\n```' }],
              },
              toasts: [],
            };
          }
          if (params.plugin_id === 'com.orbit.testing' && params.method === 'testing.ping') {
            return { result: { reply: 'pong-from-host' }, toasts: [] };
          }
        }
      }
      return orig(command, args, options);
    };
  });

  // Reload plugins catalog via Plugin Center "管理插件" -> jumps straight to 设置 -> 插件
  await page.getByRole('button', { name: '插件扩展中心', exact: true }).click();
  await page.getByRole('button', { name: '管理插件', exact: true }).click();
  const settingsDialog = page.getByRole('dialog', { name: '设置' });
  await expect(settingsDialog.getByRole('heading', { name: '插件', exact: true })).toBeVisible();
  await expect(settingsDialog.getByText('守护进程')).toBeVisible();
  await expect(settingsDialog.locator('.plugin-tag', { hasText: '工作台' })).toBeVisible();

  // Plugin highlights appear inside Keyword Highlights "插件关键词" group
  await settingsDialog.getByRole('button', { name: '关键词高亮', exact: true }).click();
  await expect(settingsDialog.getByText('插件关键词 (1)')).toBeVisible();
  await expect(settingsDialog.locator('.plugin-keyword-row')).toContainText('CrashLoopBackOff');
  await settingsDialog.getByRole('button', { name: '关闭', exact: true }).click();

  // Read-only plugin snippet appears in Snippets panel without edit/delete buttons
  await page.getByRole('button', { name: '片段', exact: true }).click();
  await expect(page.getByText('[K8s 运维] 查看异常 Pod')).toBeVisible();
  await expect(page.getByRole('button', { name: '删除', exact: true })).toHaveCount(0);
  await page.getByRole('button', { name: '关闭', exact: true }).click();

  // Declarative plugin drawer renders Markdown via AIMarkdown & "插件配置" opens Settings -> 插件
  await page.getByRole('button', { name: 'Kubernetes', exact: true }).click();
  const drawer = page.getByRole('region', { name: 'Kubernetes' });
  await expect(drawer.locator('.md-h3')).toContainText('集群概览');
  await expect(drawer.locator('.ai-code-card')).toContainText('kubectl get nodes');
  await drawer.getByRole('button', { name: '插件配置', exact: true }).click();
  await expect(page.getByRole('dialog', { name: '设置' }).getByRole('heading', { name: '插件', exact: true })).toBeVisible();

  // Open workspace_tab plugin from Plugin Settings ("打开工作台") and verify bridge + theme + permission guard
  await page.getByRole('dialog', { name: '设置' }).getByRole('button', { name: '打开工作台', exact: true }).click();
  await expect(page.getByRole('tab', { name: '测试工作台' })).toBeVisible();
  const frame = page.frameLocator('iframe.plugin-workspace-frame');
  await expect(frame.locator('#theme')).toHaveText(/dark|light/);
  await expect(frame.locator('#rpc')).toHaveText('pong-from-host');
  await expect(frame.locator('#perm')).toContainText('DENIED:');

  // Re-opening from topbar "+" menu deduplicates the tab
  await page.getByLabel('新增', { exact: true }).click();
  await page.locator('.new-menu').getByRole('button', { name: '打开测试工作台', exact: true }).click();
  await expect(page.getByRole('tab', { name: '测试工作台' })).toHaveCount(1);

  // Disabling the plugin auto-closes its workspace tab
  await page.getByRole('button', { name: '插件扩展中心', exact: true }).click();
  await page.getByRole('button', { name: '管理插件', exact: true }).click();
  const testingCard = page.locator('.plugin-card', { hasText: '接口与功能测试工作台' });
  await testingCard.getByRole('checkbox', { name: '启用' }).uncheck();
  await expect(page.getByRole('tab', { name: '测试工作台' })).toHaveCount(0);
});

test('Agent panel restart gateway button handles idle restart and active-session confirmation', async ({ page }) => {
  await page.evaluate(() => {
    const internals = (window as any).__TAURI_INTERNALS__;
    const original = internals.invoke.bind(internals);
    const state = {
      enabled: true,
      calls: [] as boolean[],
      sessions: [] as { sessionId: string; agentName: string; createdAt: number; openJobCount: number; writeServers: string[] }[],
    };
    (window as any).__restartGatewayState = state;
    internals.invoke = async (command: string, args: any, options: any) => {
      if (command === 'gateway_snapshot') {
        return {
          enabled: state.enabled,
          redactSecrets: true,
          exposed: [],
          approvals: [],
          sessions: state.sessions,
          audit: [],
        };
      }
      if (command === 'gateway_enable') {
        state.calls.push(Boolean(args?.enabled));
        state.enabled = Boolean(args?.enabled);
        if (!state.enabled) {
          state.sessions = [];
        }
        return null;
      }
      return original(command, args, options);
    };
  });

  await page.getByLabel('工作区操作').click();
  await page.getByRole('button', { name: 'Agent', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Agent 授权与活动' })).toBeVisible();

  const restartButton = page.getByRole('button', { name: '重启网关', exact: true });
  await expect(restartButton).toBeEnabled();

  // Idle restart (0 active sessions) invokes false -> true without confirmation dialog
  await restartButton.click();
  await expect.poll(() => page.evaluate(() => (window as any).__restartGatewayState.calls)).toEqual([false, true]);

  // Seed an active session and verify dismissing confirm cancels the restart
  await page.evaluate(() => {
    (window as any).__restartGatewayState.calls = [];
    (window as any).__restartGatewayState.sessions = [
      { sessionId: 'sess-1', agentName: 'Codex', createdAt: 1700000000, openJobCount: 0, writeServers: [] },
    ];
    window.dispatchEvent(new Event('focus'));
  });
  await expect(page.getByText('1 个会话')).toBeVisible();

  page.once('dialog', dialog => dialog.dismiss());
  await restartButton.click();
  await expect.poll(() => page.evaluate(() => (window as any).__restartGatewayState.calls)).toEqual([]);

  // Accepting confirm restarts the gateway and clears active sessions
  page.once('dialog', dialog => dialog.accept());
  await restartButton.click();
  await expect.poll(() => page.evaluate(() => (window as any).__restartGatewayState.calls)).toEqual([false, true]);
  await expect(page.getByText('0 个会话')).toBeVisible();
});
