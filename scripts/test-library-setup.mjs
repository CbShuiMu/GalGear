// Run after scripts/build-frontend.ps1; exercises the real Rust/WASM UI boundary.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {test} from 'node:test';

const moduleBytes = readFileSync(new URL('../dist/pkg/galgear_ui_bg.wasm', import.meta.url));
let instance = 0;

async function emptyHome() {
  const requests = [], traces = [];
  let html = '';
  globalThis.GalGearBridge = {
    scan_event(detail) { traces.push(detail); },
    request(id, command, payload) { requests.push({id, command, payload: JSON.parse(payload)}); },
    render(value) { html = value; },
    schedule_toast_expiry() {},
    schedule_download_notice_expiry() {},
    reset_scroll() {},
    local_date() { return ''; },
    local_date_time() { return ''; },
  };
  const ui = await import(`../dist/pkg/galgear_ui.js?setup-test=${++instance}`);
  ui.initSync({module: moduleBytes});
  const settings = {library_folders: [], card_size: 200, sort_by: 'title', game_edits: {}};
  const empty = {games: [], warnings: []};
  const bootstrap = () => ({settings, catalog: empty, config_path: 'fixture', version: '0.3.0'});
  const reply = (command, value) => {
    const index = requests.findIndex(request => request.command === command);
    assert.notEqual(index, -1, `Expected request: ${command}`);
    const [request] = requests.splice(index, 1);
    ui.resolve(request.id, true, JSON.stringify(value));
    return request.payload;
  };
  const finishScan = games => {
    reply('scan_library', {games, warnings: []});
    reply('get_preferences', settings);
    reply('load_game_icons', {});
    reply('enrich_library', null);
  };
  reply('bootstrap', bootstrap());
  reply('get_ai_runtime', {available: false});
  reply('get_data_sources', []);
  reply('get_fan_status_cache', {status: 'idle'});
  finishScan([]);
  assert.match(html, /class="home-empty"/);
  assert.doesNotMatch(html, /class="setup-overlay"/);
  return {
    ui, settings, reply, finishScan, requests, traces,
    get html() { return html; },
    addFolder() {
      ui.dispatch('choose-folder', '');
      reply('choose_library_folders', ['F:/Fixture']);
      settings.library_folders = ['F:/Fixture'];
      assert.deepEqual(reply('add_library_folders', {settings, added: 1, unchanged: 0, failed: []}), {paths: ['F:/Fixture']});
    },
  };
}

test('library recursion defaults on and rescans only after saving', async () => {
  const app = await emptyHome();
  app.ui.dispatch('page', 'settings');
  app.ui.dispatch('settings-section', 'library');
  assert.match(app.html, /id="recursive-scan"[^>]*aria-checked="true"/);
  for (const enabled of [false, true]) {
    app.ui.dispatch('recursive-scan', '');
    assert.ok(!app.requests.some(r => r.command === 'scan_library'));
    app.settings.recursive_scan = enabled;
    assert.deepEqual(app.reply('set_recursive_scan', app.settings), {enabled});
    assert.equal(/id="recursive-scan"[^>]*aria-checked="true"/.test(app.html), enabled);
    app.finishScan([]);
  }
});

test('failed recursion save keeps the current search scope without scanning', async () => {
  const app = await emptyHome();
  app.ui.dispatch('page', 'settings');
  app.ui.dispatch('settings-section', 'library');
  app.ui.dispatch('recursive-scan', '');
  const request = app.requests.find(r => r.command === 'set_recursive_scan');
  app.ui.resolve(request.id, false, JSON.stringify({key: 'error.config_write', args: {detail: 'fixture failure'}}));
  assert.match(app.html, /id="recursive-scan"[^>]*aria-checked="true"/);
  assert.ok(!app.requests.some(r => r.command === 'scan_library'));
});

test('sound settings default on and keep the selected volume while muted', async () => {
  const app = await emptyHome();
  app.ui.dispatch('page', 'settings');
  app.ui.dispatch('settings-section', 'sound');
  assert.match(app.html, /id="switch-sound"[^>]*aria-checked="true"/);
  assert.match(app.html, /id="switch-volume"[^>]*value="100"/);
  app.ui.dispatch('switch-volume', '37');
  app.settings.switch_sound_volume = 37;
  assert.deepEqual(app.reply('set_switch_sound', app.settings), {volume: 37});
  for (const enabled of [false, true]) {
    app.ui.dispatch('switch-sound', '');
    app.settings.switch_sound_enabled = enabled;
    assert.deepEqual(app.reply('set_switch_sound', app.settings), {enabled});
    assert.match(app.html, /id="switch-volume"[^>]*value="37"/);
    assert.equal(/id="switch-volume"[^>]*disabled/.test(app.html), !enabled);
  }
});

function game(id = 'new') {
  return {id, title: id, folder: `F:/Fixture/${id}`, executable: `F:/Fixture/${id}/game.exe`, engine: 'unknown', modified: 0};
}

for (const count of [600, 10_000]) {
  test(`${count} folders use one batch request and one scan, with repeated clicks suppressed`, async () => {
    const app = await emptyHome();
    const paths = Array.from({length: count}, (_, i) => `F:/Fixture/Library ${i}`);
    app.ui.dispatch('choose-folder', '');
    app.ui.dispatch('choose-folder', '');
    assert.equal(app.requests.filter(r => r.command === 'choose_library_folders').length, 1);
    app.reply('choose_library_folders', paths);
    app.ui.dispatch('choose-folder', '');
    assert.equal(app.requests.filter(r => r.command === 'choose_library_folders').length, 0);
    assert.equal(app.requests.filter(r => r.command === 'add_library_folders').length, 1);
    app.settings.library_folders = paths;
    assert.deepEqual(app.reply('add_library_folders', {settings: app.settings, added: count, unchanged: 0, failed: []}), {paths});
    assert.equal(app.requests.filter(r => r.command === 'scan_library').length, 1);
    assert.ok(app.html.includes(`已添加 ${count} 个`));
    app.finishScan([]);
  });
}

test('cancelled or empty selection makes no batch request', async () => {
  const app = await emptyHome();
  for (const selection of [null, []]) {
    app.ui.dispatch('choose-folder', '');
    app.reply('choose_library_folders', selection);
    assert.equal(app.requests.filter(r => r.command === 'add_library_folders').length, 0);
  }
});

test('removing a library requires confirmation and reports a failed cover cleanup', async () => {
  const app = await emptyHome();
  app.addFolder();
  app.finishScan([]);
  app.ui.dispatch('remove-folder', 'F:/Fixture');
  assert.match(app.html, /cover\.jpg/);
  assert.match(app.html, /F:\/Fixture/);
  assert.equal(app.requests.filter(r => r.command === 'remove_library_folder').length, 0);
  app.ui.dispatch('library-close', '');
  app.ui.dispatch('remove-folder-confirm', '');
  assert.equal(app.requests.filter(r => r.command === 'remove_library_folder').length, 0);

  app.ui.dispatch('remove-folder', 'F:/Fixture');
  app.ui.dispatch('remove-folder-confirm', '');
  app.settings.library_folders = [];
  assert.deepEqual(app.reply('remove_library_folder', {
    settings: app.settings,
    catalog: {games: [], warnings: []},
    warning: {key: 'error.library_cover_cleanup', args: {path: 'F:/Fixture/Game', detail: 'fixture failure'}},
  }), {path: 'F:/Fixture'});
  assert.match(app.html, /fixture failure/);
  assert.equal(app.requests.filter(r => r.command === 'scan_library').length, 1);
});

test('adding during a scan waits and performs a single follow-up scan', async () => {
  const app = await emptyHome();
  app.ui.dispatch('refresh', '');
  app.addFolder();
  assert.equal(app.requests.filter(r => r.command === 'scan_library').length, 1);
  app.reply('scan_library', {games: [], warnings: []});
  assert.equal(app.requests.filter(r => r.command === 'scan_library').length, 1);
  app.finishScan([]);
  assert.equal(app.requests.filter(r => r.command === 'scan_library').length, 0);
});

test('duplicate-only result skips scanning and save failure permits retry', async () => {
  const app = await emptyHome();
  app.ui.dispatch('choose-folder', '');
  app.reply('choose_library_folders', ['F:/Existing']);
  app.reply('add_library_folders', {settings: app.settings, added: 0, unchanged: 1, failed: []});
  assert.equal(app.requests.filter(r => r.command === 'scan_library').length, 0);
  app.ui.dispatch('choose-folder', '');
  app.reply('choose_library_folders', ['F:/New']);
  const index = app.requests.findIndex(r => r.command === 'add_library_folders');
  const [request] = app.requests.splice(index, 1);
  app.ui.resolve(request.id, false, JSON.stringify({key: 'error.config_write', args: {detail: 'fixture failure'}}));
  assert.equal(app.requests.filter(r => r.command === 'scan_library').length, 0);
  assert.match(app.html, /fixture failure/);
  app.ui.dispatch('choose-folder', '');
  assert.equal(app.requests.filter(r => r.command === 'choose_library_folders').length, 1);
});

for (const count of [600, 10_000]) {
  test(`${count} failures render 40 escaped paths per page and preserve successful additions`, async () => {
    const app = await emptyHome();
    const failed = Array.from({length: count}, (_, i) => ({path: `F:/<bad-${i}>`, error: {key: 'error.folder_select'}}));
    app.ui.dispatch('choose-folder', '');
    app.reply('choose_library_folders', ['F:/Good', ...failed.map(f => f.path)]);
    app.settings.library_folders = ['F:/Good'];
    app.reply('add_library_folders', {settings: app.settings, added: 1, unchanged: 0, failed});
    assert.equal((app.html.match(/<li><strong>/g) ?? []).length, 40);
    assert.match(app.html, /&lt;bad-0&gt;/);
    assert.doesNotMatch(app.html, /<bad-0>/);
    app.settings.game_edits.new = {setup_pending: true};
    app.finishScan([game()]);
    assert.doesNotMatch(app.html, /class="setup-overlay"/);
    app.ui.dispatch('folder-failures-page', String(Math.ceil(count / 40) - 1));
    assert.ok(app.html.includes(`&lt;bad-${count - 1}&gt;`));
    assert.doesNotMatch(app.html, /&lt;bad-0&gt;/);
    app.ui.dispatch('folder-failures-page', '999999999');
    assert.ok(app.html.includes(`&lt;bad-${count - 1}&gt;`));
    assert.equal((app.html.match(/<li><strong>/g) ?? []).length, 40);
    app.ui.dispatch('library-close', '');
    assert.match(app.html, /class="setup-overlay"/);
  });
}

test('600 automatic searches keep three slots, advance after failures and retry only unresolved games', async () => {
  const app = await emptyHome();
  const games = Array.from({length: 600}, (_, i) => game(`scrape-${i}`));
  app.addFolder();
  games.forEach(game => { app.settings.game_edits[game.id] = {setup_pending: true}; });
  app.finishScan(games);
  app.ui.dispatch('setup-auto', '');
  assert.match(app.html, /id="setup-scrape-toast" class="toast save-ai-toast"[^>]*><span class="notification-progress-icon" aria-hidden="true"><\/span>/);
  assert.match(app.html, /正在刮削 0\/600/);
  let failed = 0;
  for (let completed = 1; completed <= 600; completed++) {
    const active = app.requests.filter(request => request.command === 'search_metadata');
    assert.equal(active.length, Math.min(3, 601 - completed));
    // 逆序完成模拟不同数据源和网络延迟，确保队列不依赖响应顺序。
    const index = app.requests.findLastIndex(request => request.command === 'search_metadata');
    const [request] = app.requests.splice(index, 1);
    const mode = completed % 10;
    if (mode === 0) {
      failed++;
      app.ui.resolve(request.id, false, JSON.stringify({key: 'setup.search_timeout'}));
    } else if (mode === 5 || mode === 7) {
      failed++;
      app.ui.resolve(request.id, true, mode === 5 ? '[]' : '{broken');
    } else {
      app.ui.resolve(request.id, true, JSON.stringify([{title: request.payload.query, url: `https://vndb.org/v${completed}`}]));
    }
    if (completed < 600) assert.match(app.html, new RegExp(`正在刮削 ${completed}/600`));
  }
  assert.equal(failed, 180);
  assert.doesNotMatch(app.html, /id="setup-scrape-toast"/);
  assert.match(app.html, /刮削完成 600\/600 · 未匹配或失败 180/);
  assert.equal(app.requests.filter(request => request.command === 'search_metadata').length, 0);
  app.ui.dispatch('setup-auto', '');
  assert.match(app.html, /正在刮削 0\/180/);
  app.ui.dispatch('setup-auto-stop', '');
  assert.doesNotMatch(app.html, /id="setup-scrape-toast"/);
});

test('stop and restart wait for old requests and ignore their late results', async () => {
  const app = await emptyHome();
  const games = Array.from({length: 6}, (_, i) => game(`restart-${i}`));
  app.addFolder();
  games.forEach(game => { app.settings.game_edits[game.id] = {setup_pending: true}; });
  app.finishScan(games);
  app.ui.dispatch('setup-auto', '');
  const oldRequests = app.requests.filter(request => request.command === 'search_metadata');
  assert.equal(oldRequests.length, 3);
  app.ui.dispatch('setup-auto-stop', '');
  app.ui.dispatch('setup-auto', '');
  assert.equal(app.requests.filter(request => request.command === 'search_metadata').length, 3);
  for (const old of oldRequests) {
    app.requests.splice(app.requests.indexOf(old), 1);
    app.ui.resolve(old.id, true, '[{"title":"stale","url":"https://vndb.org/v999"}]');
    assert.match(app.html, /正在刮削 0\/6/);
    assert.doesNotMatch(app.html, /stale|v999/);
    assert.equal(app.requests.filter(request => request.command === 'search_metadata').length, 3);
  }
  for (let i = 0; i < 6; i++) app.reply('search_metadata', [{title: 'Fresh', url: 'https://vndb.org/v1'}]);
  assert.match(app.html, /刮削完成 6\/6/);
  assert.doesNotMatch(app.html, /id="setup-scrape-toast"/);
});

test('batch confirmation accepts a single-game edit response', async () => {
  const app = await emptyHome();
  app.addFolder();
  app.settings.game_edits.new = {setup_pending: true};
  app.finishScan([game()]);
  app.ui.dispatch('setup-auto', '');
  app.reply('search_metadata', [{title: 'Matched', url: 'https://vndb.org/v1'}]);
  app.ui.dispatch('setup-save', '');
  assert.match(app.html, /id="setup-save-toast" class="toast save-ai-toast stage-toast"[^>]*><span class="stage-toast-symbol"><span class="notification-progress-icon" aria-hidden="true"><\/span>/);
  assert.match(app.html, /正在准备导入…/);
  app.reply('complete_game_setup', {
    game: game(), edit: {setup_confirmed: true, setup_pending: false, launcher_pending: true},
  });
  assert.doesNotMatch(app.html, /id="setup-title"/);
  assert.match(app.html, /id="home-game-new"/);
  assert.doesNotMatch(app.html, /id="setup-save-toast"[^>]*>[\s\S]*?notification-progress-icon/);
  assert.match(app.html, /已添加到游戏库/);
});

test('save progress follows backend stages with a fixed batch total and resets on retry', async () => {
  const app = await emptyHome();
  const games = Array.from({length: 6}, (_, i) => game(`save-${i}`));
  app.addFolder();
  games.forEach(game => { app.settings.game_edits[game.id] = {setup_pending: true}; });
  app.finishScan(games);
  app.ui.dispatch('setup-save', '');
  assert.doesNotMatch(app.html, /id="setup-save-toast"/);
  app.ui.dispatch('setup-auto', '');
  for (let i = 0; i < games.length; i++) {
    app.reply('search_metadata', i < 5 ? [{title: 'Matched', url: `https://vndb.org/v${i + 1}`}] : []);
  }
  app.ui.dispatch('setup-save', '');
  assert.match(app.html, /正在准备导入…（游戏 0\/5）/);
  app.ui.dispatch('setup-save', '');
  const batch = app.requests.find(request => request.command === 'complete_game_setup_batch');
  assert.equal(app.requests.filter(request => request.command === 'complete_game_setup_batch').length, 1);
  assert.equal(batch.payload.inputs.length, 5);
  app.ui.setup_save_progress(JSON.stringify({requestId: batch.id + 1, sequence: 1, stage: "cover", current: 5, total: 5}));
  assert.match(app.html, /正在准备导入…（游戏 0\/5）/);
  app.ui.setup_save_progress(JSON.stringify({requestId: batch.id, sequence: 2, stage: "cover", current: 4, total: 5}));
  assert.match(app.html, /2\/3 · 正在下载封面…（游戏 4\/5）/);
  const latest = app.html;
  app.ui.setup_save_progress(JSON.stringify({requestId: batch.id, sequence: 1, stage: 'metadata', current: 1, total: 5}));
  app.ui.setup_save_progress(JSON.stringify({requestId: batch.id, sequence: 3, stage: 'saving', current: 5, total: 6}));
  app.ui.setup_save_progress('{bad json');
  assert.equal(app.html, latest);
  assert.equal((app.html.match(/data-setup-game=/g) ?? []).length, 6);
  app.reply('complete_game_setup_batch', {items: batch.payload.inputs.map((input, index) => ({
    id: input.id,
    result: index === 1 || index === 3 ? {Err: {key: 'error.network', args: {detail: 'fixture offline'}}} : {Ok: {
      game: games.find(game => game.id === input.id),
      edit: {setup_confirmed: true, setup_pending: false, launcher_pending: true},
    }},
  })).reverse(), warning: null});
  assert.doesNotMatch(app.html, /id="setup-save-toast"[^>]*>[\s\S]*?notification-progress-icon/);
  assert.match(app.html, /class="toast save-ai-toast stage-toast error"/);
  assert.match(app.html, /fixture offline/);
  assert.equal((app.html.match(/data-setup-game=/g) ?? []).length, 3);
  app.ui.dispatch('setup-save', '');
  const retry = app.requests.find(request => request.command === 'complete_game_setup_batch');
  assert.equal(retry.payload.inputs.length, 2);
  app.ui.setup_save_progress(JSON.stringify({requestId: batch.id, sequence: 3, stage: "saving", current: 5, total: 5}));
  assert.match(app.html, /正在准备导入…（游戏 0\/2）/);
  app.reply('complete_game_setup_batch', {items: retry.payload.inputs.map(input => ({
    id: input.id, result: {Ok: {game: games.find(game => game.id === input.id), edit: {setup_confirmed: true}}},
  }))});
  assert.doesNotMatch(app.html, /id="setup-save-toast"[^>]*>[\s\S]*?notification-progress-icon/);
  assert.match(app.html, /已添加到游戏库（游戏 2\/2）/);
  assert.equal((app.html.match(/data-setup-game=/g) ?? []).length, 1);
});

test('single import can skip cover, waits for persistence, and ignores progress after success', async () => {
  const app = await emptyHome();
  app.addFolder();
  app.settings.game_edits.new = {setup_pending: true};
  app.finishScan([game()]);
  app.ui.dispatch('setup-auto', '');
  app.reply('search_metadata', [{title: 'Matched', url: 'https://vndb.org/v1'}]);
  app.ui.dispatch('setup-save', '');
  const request = app.requests.find(request => request.command === 'complete_game_setup');
  assert.equal(request.payload.requestId, request.id);
  const progress = (sequence, stage, error = null) => app.ui.setup_save_progress(JSON.stringify({
    requestId: request.id, sequence, stage, error, current: 1, total: 1,
  }));
  progress(1, 'metadata');
  assert.match(app.html, /stage-toast-current">1\/3 · 正在读取游戏资料…<\/span>/);
  progress(2, 'saving');
  assert.match(app.html, /stage-toast-current">3\/3 · 正在保存到游戏库…<\/span>/);
  assert.doesNotMatch(app.html, /正在下载封面|已添加到游戏库/);
  app.reply('complete_game_setup', {game: game(), edit: {setup_confirmed: true}});
  assert.match(app.html, /已添加到游戏库/);
  const completed = app.html;
  progress(99, 'cover');
  assert.equal(app.html, completed);
});

test('a real cover failure is visible immediately and retained after the library is saved', async () => {
  const app = await emptyHome();
  app.addFolder();
  app.settings.game_edits.new = {setup_pending: true};
  app.finishScan([game()]);
  app.ui.dispatch('setup-auto', '');
  app.reply('search_metadata', [{title: 'Matched', url: 'https://vndb.org/v1'}]);
  app.ui.dispatch('setup-save', '');
  const request = app.requests.find(request => request.command === 'complete_game_setup');
  const error = {key: 'error.network', args: {detail: '<cover offline>'}};
  app.ui.setup_save_progress(JSON.stringify({requestId: request.id, sequence: 1, current: 1, total: 1, error}));
  assert.match(app.html, /role="alert"[\s\S]*data-immediate="true"[\s\S]*&lt;cover offline&gt;/);
  app.reply('complete_game_setup', {game: {...game(), metadata_warning: error}, edit: {setup_confirmed: true}});
  assert.match(app.html, /&lt;cover offline&gt;/);
  assert.doesNotMatch(app.html, /stage-toast-current">\d+\/\d+ ·/);
  assert.doesNotMatch(app.html, /已添加到游戏库/);
});

test('result warnings survive a missing progress event while old game warnings do not fail a new import', async () => {
  for (const currentWarning of [false, true]) {
    const app = await emptyHome();
    app.addFolder();
    app.settings.game_edits.new = {setup_pending: true};
    app.finishScan([game()]);
    app.ui.dispatch('setup-auto', '');
    app.reply('search_metadata', [{title: 'Matched', url: 'https://vndb.org/v1'}]);
    app.ui.dispatch('setup-save', '');
    app.reply('complete_game_setup', {
      game: {...game(), metadata_warning: {key: 'error.network', args: {detail: 'old warning'}}},
      edit: {setup_confirmed: true},
      warning: currentWarning ? {key: 'error.network', args: {detail: 'current cover failure'}} : null,
    });
    if (currentWarning) {
      assert.match(app.html, /current cover failure/);
      assert.doesNotMatch(app.html, /已添加到游戏库/);
    } else {
      assert.match(app.html, /已添加到游戏库/);
    }
  }
});

test('automatic search preserves current edited text and confirms a single translated result', async () => {
  const app = await emptyHome();
  app.addFolder();
  app.settings.game_edits.new = {setup_pending: true};
  const imported = {...game(), title: '8  援女交際 ～亜梨紗の情事～', folder: 'F:/Fixture/8  援女交際 ～亜梨紗の情事～/game'};
  app.finishScan([imported]);
  assert.match(app.html, /value="8  援女交際 ～亜梨紗の情事～"/);
  const query = '9  手动修改的名称';
  app.ui.input_changed('setup-query:new', query);
  app.ui.dispatch('setup-auto', '');
  assert.deepEqual(app.reply('search_metadata', [
    {title: '数据源译名', url: 'https://vndb.org/v1'},
  ]), {query, source: 'nextmoe'});
  assert.match(app.html, /value="9  手动修改的名称"/);
  assert.match(app.html, /data-action="setup-confirm-launcher" data-value="new" aria-pressed="true"/);
  assert.equal(app.requests.some(request => request.command === 'complete_game_setup'), false);
  app.ui.dispatch('setup-save', '');
  assert.equal(app.requests.filter(request => request.command === 'complete_game_setup').length, 1);
});

test('multiple automatic candidates with a matching first title confirm and remain editable before saving', async () => {
  const app = await emptyHome();
  app.addFolder();
  app.settings.game_edits.new = {setup_pending: true};
  app.finishScan([game()]);
  app.ui.input_changed('setup-query:new', '白色相簿');
  app.ui.dispatch('setup-auto', '');
  const first = {title: '白色相簿', url: 'https://vndb.org/v1'};
  const second = {title: '白色相簿2', url: 'https://vndb.org/v2'};
  assert.equal(app.reply('search_metadata', [first, second]).query, '白色相簿');
  assert.match(app.html, /data-action="setup-confirm-launcher" data-value="new" aria-pressed="true"/);
  assert.match(app.html, /未匹配或失败 0/);
  assert.equal(app.requests.some(request => request.command === 'complete_game_setup'), false);
  app.ui.dispatch('choice-toggle', 'setup-candidate:new');
  assert.match(app.html, /白色相簿2/);
  app.ui.dispatch('choice-toggle', 'setup-candidate:new');
  app.ui.dispatch('setup-save', '');
  const save = app.requests.find(request => request.command === 'complete_game_setup');
  assert.equal(save?.payload.url, first.url);
  assert.equal(save?.payload.confirmed, true);
});

test('multiple automatic candidates with a different first title preselect it and require confirmation before saving', async () => {
  const app = await emptyHome();
  app.addFolder();
  app.settings.game_edits.new = {setup_pending: true};
  app.finishScan([game()]);
  app.ui.dispatch('setup-auto', '');
  const first = {title: 'First candidate', url: 'https://vndb.org/v1'};
  const exact = {title: 'Exact match', url: 'https://vndb.org/v2'};
  app.reply('search_metadata', [first, exact]);
  assert.match(app.html, /First candidate/);
  assert.match(app.html, /data-action="setup-confirm-launcher" data-value="new" aria-pressed="false"/);
  assert.match(app.html, /未匹配或失败 1/);
  app.ui.dispatch('setup-save', '');
  assert.equal(app.requests.some(request => request.command === 'complete_game_setup'), false);

  app.ui.dispatch('choice-toggle', 'setup-candidate:new');
  assert.match(app.html, /Exact match/);
  app.ui.dispatch('choice-toggle', 'setup-candidate:new');
  app.ui.dispatch('setup-confirm-launcher', 'new');
  app.ui.dispatch('setup-save', '');
  const save = app.requests.find(request => request.command === 'complete_game_setup');
  assert.equal(save?.payload.url, first.url);
  assert.equal(save?.payload.confirmed, true);
});

test('candidate dropdown renders separate escaped title, brand and release rows', async () => {
  const app = await emptyHome();
  app.addFolder();
  app.settings.game_edits.new = {setup_pending: true};
  app.finishScan([game()]);
  app.ui.dispatch('setup-search', 'new');
  app.reply('search_metadata', [{title: 'Game <Title>', brand: 'Brand & Studio', release_date: '2003-02-28', url: 'https://vndb.org/v1'}]);
  app.ui.dispatch('choice-toggle', 'setup-candidate:new');
  assert.match(app.html, /<span class="choice-copy"><span>Game &lt;Title&gt;<\/span><small>Brand &amp; Studio<\/small><small>2003-02-28<\/small><\/span>/);
});

test('empty search replaces the disabled candidate picker with a notice and clears it on retry', async () => {
  const app = await emptyHome();
  app.addFolder();
  app.settings.game_edits.new = {setup_pending: true};
  app.finishScan([game()]);
  app.ui.dispatch('setup-search', 'new');
  app.reply('search_metadata', []);
  assert.match(app.html, /class="setup-notice" role="status"/);
  assert.match(app.html, /没有找到对应词条，请修改名称或切换数据源后重试。/);
  assert.doesNotMatch(app.html, /data-value="setup-candidate:new"/);
  assert.match(app.html, /data-action="setup-confirm-launcher"[^>]*disabled/);
  app.ui.dispatch('setup-search', 'new');
  assert.doesNotMatch(app.html, /class="setup-notice"/);
  app.reply('search_metadata', [{title: 'Recovered', url: 'https://vndb.org/v1'}]);
  assert.match(app.html, /data-value="setup-candidate:new"/);
  app.ui.dispatch('setup-candidate', JSON.stringify(['new', 'https://vndb.org/v1']));
  app.ui.dispatch('setup-confirm-launcher', 'new');
  assert.match(app.html, /data-action="setup-confirm-launcher"[^>]*aria-pressed="true"/);
  assert.doesNotMatch(app.html, /class="setup-notice"/);
});

test('search failure shows an escaped alert without a misleading empty-result notice', async () => {
  const app = await emptyHome();
  app.addFolder();
  app.settings.game_edits.new = {setup_pending: true};
  app.finishScan([game()]);
  app.ui.dispatch('setup-search', 'new');
  const index = app.requests.findIndex(request => request.command === 'search_metadata');
  const [request] = app.requests.splice(index, 1);
  app.ui.resolve(request.id, false, JSON.stringify({key: 'error.read_data', args: {detail: '<offline> & retry'}}));
  assert.match(app.html, /class="setup-notice" role="alert"/);
  assert.match(app.html, /&lt;offline&gt; &amp; retry/);
  assert.doesNotMatch(app.html, /<offline>|没有找到对应词条/);
  app.ui.dispatch('setup-search', 'new');
  assert.doesNotMatch(app.html, /class="setup-notice"/);
  app.reply('search_metadata', []);
  assert.match(app.html, /class="setup-notice" role="status"/);
  assert.doesNotMatch(app.html, /class="setup-notice" role="alert"/);
});

test('custom order is the last sort option', async () => {
  const app = await emptyHome();
  app.ui.dispatch('page', 'games');
  app.ui.dispatch('choice-toggle', 'sort');
  const options = [...app.html.matchAll(/class="choice-option[^>]*data-value="([^\"]+)"/g)].map(match => match[1]);
  assert.equal(options.length, 5);
  assert.equal(options.at(-1), '[&quot;sort&quot;,&quot;custom&quot;]');
});

for (const mode of ['normal', 'locale']) {
  test(`detail starts in ${mode} mode when the runtime status is unknown`, async () => {
    const app = await emptyHome();
    app.settings.game_edits.new = {setup_confirmed: true, launch_mode: mode};
    app.ui.library_devices_changed();
    app.finishScan([game()]);
    app.ui.dispatch('game-detail', 'new');
    app.ui.runtime_updated(JSON.stringify({new: 'unknown'}));

    app.ui.dispatch('launch', 'new');
    assert.deepEqual(app.reply('launch_game', null), {id: 'new', mode});
    assert.doesNotMatch(app.html, /data-action="confirm-action"/);

    app.ui.runtime_updated(JSON.stringify({new: 'running'}));
    app.ui.dispatch('launch', 'new');
    assert.equal(app.requests.some(request => request.command === 'launch_game'), false);
  });
}

test('first launch saves the sole executable without a picker and uses its fresh runtime status', async () => {
  const app = await emptyHome();
  const executable = 'F:/Fixture/new/only.exe';
  app.settings.game_edits.new = {setup_confirmed: true, launcher_pending: true};
  app.ui.library_devices_changed();
  app.finishScan([{...game(), executable: null}]);
  app.ui.runtime_updated(JSON.stringify({new: 'unknown'}));

  app.ui.dispatch('launch', 'new');
  assert.doesNotMatch(app.html, /id="launcher-title"/);
  app.reply('list_game_executables', [{path: executable, name: 'only.exe', icon: null}]);
  assert.doesNotMatch(app.html, /id="launcher-title"/);
  assert.equal(app.requests.some(request => request.command === 'launch_game'), false);

  app.settings.game_edits.new.launcher_pending = false;
  assert.deepEqual(app.reply('confirm_game_executable', {
    game: {...game(), executable}, settings: app.settings, runtime: 'stopped',
  }), {id: 'new', executable});
  assert.doesNotMatch(app.html, /launcher-title/);
  assert.deepEqual(app.reply('launch_game', null), {id: 'new', mode: 'normal'});

  app.ui.dispatch('launch', 'new');
  assert.equal(app.requests.some(request => request.command === 'list_game_executables'), false);
  assert.equal(app.reply('launch_game', null).id, 'new');
});

test('first launch waits for executable confirmation and failed saves remain retryable', async () => {
  const app = await emptyHome();
  app.settings.game_edits.new = {setup_confirmed: true, launcher_pending: true};
  app.ui.library_devices_changed();
  app.finishScan([{...game(), executable: null}]);
  assert.doesNotMatch(app.html, /class="[^\"]*game-launch-button[^\"]*"[^>]*disabled/);
  app.ui.runtime_updated(JSON.stringify({new: 'stopped'}));
  app.ui.dispatch('launch-normal', 'new');
  app.reply('list_game_executables', [
    {path: 'F:/Fixture/new/game.exe', name: 'game.exe', icon: null},
    {path: 'F:/Fixture/new/patch.exe', name: '汉化启动器.exe', icon: null},
  ]);
  assert.match(app.html, /class="launcher-list"/);
  assert.match(app.html, /汉化启动器.exe/);
  app.ui.dispatch('launcher-select', 'F:/Fixture/new/patch.exe');
  app.ui.dispatch('launcher-save', '');
  const index = app.requests.findIndex(request => request.command === 'confirm_game_executable');
  assert.notEqual(index, -1);
  const [failed] = app.requests.splice(index, 1);
  app.ui.resolve(failed.id, false, JSON.stringify({key: 'error.operation', args: {}}));
  assert.match(app.html, /class="launcher-list"/);
  assert.equal(app.requests.some(request => request.command === 'launch_game'), false);
  app.ui.dispatch('launcher-save', '');
  app.settings.game_edits.new.launcher_pending = false;
  app.reply('confirm_game_executable', {game: {...game(), executable: 'F:/Fixture/new/patch.exe'}, settings: app.settings});
  assert.doesNotMatch(app.html, /class="launcher-list"/);
  assert.equal(app.requests.some(request => request.command === 'launch_game'), true);
});

test('large setup renders a bounded scroll window and scan progress accepts counters without game payloads', async () => {
  const app = await emptyHome();
  app.addFolder();
  app.ui.scan_progress(JSON.stringify({folders_scanned: 13, completed: 12, total: 600}));
  assert.match(app.html, /12\/600/);
  assert.match(app.html, /id="library-import-toast" class="toast save-ai-toast"[^>]*><span class="notification-progress-icon" aria-hidden="true"><\/span>/);
  assert.doesNotMatch(app.html, /<progress|class="import-progress"/);
  app.ui.scan_progress(JSON.stringify({folders_scanned: 14, completed: 13, total: 600}));
  assert.match(app.html, /13\/600/);
  assert.doesNotMatch(app.html, /12\/600/);
  const games = Array.from({length: 600}, (_, index) => game(`bulk-${index}`));
  games.forEach(game => { app.settings.game_edits[game.id] = {setup_pending: true}; });
  app.finishScan(games);
  assert.doesNotMatch(app.html, /id="library-import-toast"/);
  assert.equal((app.html.match(/data-setup-game=/g) || []).length, 32);
  assert.match(app.html, /data-setup-game="bulk-0"/);
  assert.doesNotMatch(app.html, /setup-pagination|setup-page/);
  assert.match(app.html, /data-setup-total="600"/);
  assert.match(app.html, /data-setup-spacer-rows="568"/);
  assert.doesNotMatch(app.html, /style="height:calc\(var\(--setup-row-height\)/);
  app.ui.input_changed('setup-query:bulk-0', 'Edited draft');
  app.ui.setup_viewport(568, 32, 'bulk-0');
  assert.equal((app.html.match(/data-setup-game=/g) || []).length, 33);
  assert.match(app.html, /value="Edited draft"/);
  app.ui.setup_viewport(568, 32, '');
  assert.match(app.html, /data-setup-game="bulk-599"/);
  assert.equal((app.html.match(/data-setup-game=/g) || []).length, 32);
  assert.doesNotMatch(app.html, /data-action="setup-browse"/);
  app.ui.setup_viewport(0, 32, '');
  assert.match(app.html, /value="Edited draft"/);
  app.ui.setup_viewport(0xffffffff, 0xffffffff, '');
  assert.match(app.html, /data-setup-game="bulk-599"/);
  assert.equal((app.html.match(/data-setup-game=/g) || []).length, 80);
});

test('saving a virtualized batch drains every row and clamps the shrinking viewport', async () => {
  const app = await emptyHome();
  const games = Array.from({length: 90}, (_, index) => game('save-' + index));
  app.addFolder();
  games.forEach(game => { app.settings.game_edits[game.id] = {setup_pending: true}; });
  app.finishScan(games);
  app.ui.dispatch('setup-auto', '');
  for (let index = 0; index < games.length; index++) {
    app.reply('search_metadata', [{title: 'Matched', url: 'https://vndb.org/v1'}]);
  }
  app.ui.setup_viewport(70, 20, '');
  app.ui.dispatch('setup-save', '');
  const request = app.requests.find(request => request.command === 'complete_game_setup_batch');
  assert.ok(request);
  assert.equal(request.payload.inputs.length, games.length);
  assert.ok((app.html.match(/data-setup-game=/g) || []).length <= 20);
  const items = request.payload.inputs.map(input => {
    const saved = games.find(game => game.id === input.id);
    const edit = {setup_confirmed: true, launcher_pending: true};
    app.settings.game_edits[saved.id] = edit;
    return {id: saved.id, result: {Ok: {game: saved, edit}}};
  });
  app.reply('complete_game_setup_batch', {items});
  assert.doesNotMatch(app.html, /class="setup-overlay"/);
});

test('first library added from empty home opens setup even without progress events', async () => {
  const app = await emptyHome();
  app.addFolder();
  app.settings.game_edits.new = {setup_pending: true};
  app.finishScan([game()]);
  assert.match(app.html, /id="setup-title">确认游戏资料/);
  assert.match(app.html, /data-setup-game="new"/);
  assert.doesNotMatch(app.html, /id="home-game-new"/);
});

test('readded library displays every restored game awaiting confirmation', async () => {
  const app = await emptyHome();
  const games = Array.from({length: 10}, (_, index) => game(`restored-${index}`));
  for (const game of games) app.settings.game_edits[game.id] = {setup_pending: true, setup_confirmed: false};
  app.addFolder();
  app.ui.scan_progress(JSON.stringify({games, folders_scanned: 10}));
  app.finishScan(games);
  assert.equal((app.html.match(/data-setup-game=/g) || []).length, 10);
  assert.match(app.html, /id="setup-title">确认游戏资料/);
});

test('adding a folder again reopens games deferred on the empty home', async () => {
  const app = await emptyHome();
  app.addFolder();
  app.finishScan([game()]);
  app.ui.dispatch('setup-defer-all', '');
  assert.match(app.html, /class="home-empty"/);
  assert.doesNotMatch(app.html, /class="setup-overlay"/);
  app.addFolder();
  app.finishScan([game()]);
  assert.match(app.html, /data-setup-game="new"/);
});

test('refresh after deferral shows only remaining and newly detected games', async () => {
  const app = await emptyHome();
  app.addFolder();
  app.finishScan([game('deleted'), game('kept')]);
  assert.match(app.html, /data-setup-game="deleted"/);
  app.ui.dispatch('setup-defer-all', '');
  app.ui.dispatch('refresh', '');
  app.finishScan([game('kept'), game('added')]);
  assert.doesNotMatch(app.html, /data-setup-game="deleted"/);
  assert.match(app.html, /data-setup-game="kept"/);
  assert.match(app.html, /data-setup-game="added"/);
  app.ui.dispatch('setup-defer-all', '');
  app.ui.dispatch('refresh', '');
  app.finishScan([]);
  assert.doesNotMatch(app.html, /class="setup-overlay"/);
});

test('cancelling the folder chooser keeps deferred games deferred', async () => {
  const app = await emptyHome();
  app.addFolder();
  app.finishScan([game()]);
  app.ui.dispatch('setup-defer-all', '');
  app.ui.dispatch('choose-folder', '');
  app.reply('choose_library_folders', null);
  assert.doesNotMatch(app.html, /class="setup-overlay"/);
});

test('scanning an empty directory does not open an empty setup dialog', async () => {
  const app = await emptyHome();
  app.addFolder();
  app.finishScan([]);
  assert.match(app.html, /class="home-empty"/);
  assert.doesNotMatch(app.html, /class="setup-overlay"/);
});


test('offline game remains accessible with a permanent path warning and disabled configuration', async () => {
  const app = await emptyHome();
  app.settings.game_edits.offline = {setup_confirmed: true};
  app.ui.library_devices_changed();
  app.finishScan([{...game('offline'), available: false}]);
  app.ui.dispatch('page', 'games');
  assert.match(app.html, /class="path-warning"/);
  app.ui.dispatch('game-detail', 'offline');
  assert.match(app.html, /id="detail-title">offline/);
  assert.match(app.html, /data-action="game-settings"[^>]*disabled/);
  assert.match(app.html, /data-action="launch"[^>]*disabled/);
  app.ui.dispatch('game-settings', '');
  assert.doesNotMatch(app.html, /class="editor-dialog game-settings-dialog"/);
  app.ui.dispatch('page', 'games');
  app.ui.dispatch('card-delete', 'offline');
  assert.match(app.html, /永久删除/);
  assert.match(app.html, /重新导入/);
});

test('device changes coalesce and rescan after an in-flight scan', async () => {
  const app = await emptyHome();
  app.ui.library_devices_changed();
  app.ui.library_devices_changed();
  app.ui.library_devices_changed();
  assert.equal(app.requests.filter(r => r.command === 'scan_library').length, 1);
  app.finishScan([]);
  assert.equal(app.requests.filter(r => r.command === 'scan_library').length, 1);
  app.finishScan([]);
  assert.equal(app.requests.filter(r => r.command === 'scan_library').length, 0);
  assert.doesNotMatch(app.html, /扫描完成/);
});

test('disconnecting a drive disables an already open configuration editor', async () => {
  const app = await emptyHome();
  app.settings.game_edits.game = {setup_confirmed: true};
  app.ui.library_devices_changed();
  app.finishScan([{...game('game'), available: true}]);
  app.ui.dispatch('game-detail', 'game');
  app.ui.dispatch('game-settings', '');
  app.ui.dispatch('detail-edit', '');
  assert.match(app.html, /class="configuration-fields"/);
  assert.doesNotMatch(app.html, /class="configuration-fields" disabled/);
  app.ui.library_devices_changed();
  app.finishScan([{...game('game'), available: false}]);
  assert.match(app.html, /class="configuration-fields" disabled/);
  assert.match(app.html, /data-action="detail-save"[^>]*disabled/);
});

test('scan diagnostics cover pending rows, matching and deferral without search data', async () => {
  const app = await emptyHome();
  app.addFolder();
  const id = 'a'.repeat(64);
  app.finishScan([{...game(id), title: 'private-title'}]);
  assert.ok(app.traces.some(line => line.includes('setup_state open=true rows=1')));
  assert.ok(app.traces.includes('setup_items status=pending ids=' + id));
  app.ui.dispatch('setup-auto', '');
  app.reply('search_metadata', []);
  assert.ok(app.traces.some(line => line.includes('decision=no_match')));
  app.ui.dispatch('setup-defer-all', '');
  assert.ok(app.traces.includes('setup_items status=deferred ids=' + id));
  assert.doesNotMatch(app.traces.join(' '), /private-title|Fixture/);
});

test('a library root cannot open the block confirmation', async () => {
  const app = await emptyHome();
  app.addFolder();
  app.finishScan([{...game(), folder: 'f:\\fixture\\', executable: 'F:/Fixture/game.exe'}]);
  assert.match(app.html, /data-setup-game="new"/);
  assert.doesNotMatch(app.html, /data-action="setup-block-folder"/);
  app.ui.dispatch('setup-block-folder', 'new');
  assert.doesNotMatch(app.html, /role="alertdialog"/);
});

test('block a scan folder and restore it from its library', async () => {
  const app = await emptyHome();
  app.addFolder();
  app.finishScan([game()]);
  assert.match(app.html, /data-action="setup-block-folder" data-value="new"/);
  app.ui.dispatch('setup-block-folder', 'new');
  assert.match(app.html, /role="alertdialog"/);
  assert.equal(app.requests.filter(r => r.command === 'change_blocked_folders').length, 0);
  app.ui.dispatch('setup-block-cancel', '');
  assert.doesNotMatch(app.html, /role="alertdialog"/);
  assert.match(app.html, /data-setup-game="new"/);
  app.ui.dispatch('setup-block-folder', 'new');
  app.ui.dispatch('setup-block-confirm', '');
  app.ui.dispatch('setup-block-confirm', '');
  assert.equal(app.requests.filter(r => r.command === 'change_blocked_folders').length, 1);
  const saved = {settings: app.settings, catalog: {games: [], warnings: []}};
  assert.deepEqual(app.reply('change_blocked_folders', saved), {change: {action: 'block', id: 'new'}});
  assert.doesNotMatch(app.html, /class="setup-overlay"/);
  app.ui.dispatch('page', 'settings');
  app.ui.dispatch('settings-section', 'library');
  assert.match(app.html, /data-action="blocked-open"/);
  app.ui.dispatch('blocked-open', 'F:/Fixture');
  assert.deepEqual(app.reply('list_blocked_folders', [game().folder]), {root: 'F:/Fixture'});
  assert.match(app.html, /data-action="blocked-restore-all"/);
  app.ui.dispatch('blocked-restore', game().folder);
  assert.deepEqual(app.reply('change_blocked_folders', saved),
    {change: {action: 'restore', root: 'F:/Fixture', path: game().folder}});
  app.finishScan([game()]);
  assert.match(app.html, /data-action="setup-block-folder" data-value="new"/);
});
