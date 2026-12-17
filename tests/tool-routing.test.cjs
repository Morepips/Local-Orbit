'use strict';
// Run with the Node runtime staged by the Windows build or with node --test.
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const path = require('node:path');
const src = fs.readFileSync(path.join(__dirname, '../frontend/app.js'), 'utf8');
function section(start, end) {
  const i = src.indexOf(start);
  const j = src.indexOf(end, i);
  assert.ok(i >= 0 && j > i, start);
  return src.slice(i, j);
}
const context = {homeDirectory:'Home'};
vm.createContext(context);
vm.runInContext(section('const desktopActions =', 'function requestNeedsDesktopTools(') +
    section('function excludedTaskTools(', 'function cancelConversationWork(') +
    section('function isShellTool(', 'function toolTitle('), context);
test('select relevant tools for the first call and preserve exclusions', () => {
  assert.equal(context.taskRoute('Debug the codebase and fix unit tests'), 'project');
  assert.equal(context.taskRoute('Use only the Windows Settings GUI to change the theme'), 'gui');
  assert.equal(context.taskRoute('Research the project online'), 'general');
  const excluded = context.firstToolExclusions('project', ['run_terminal']);
  assert.ok(excluded.includes('run_terminal') && excluded.includes('capture_screen'));
  assert.ok(!excluded.includes('grep_files'));
  assert.deepEqual([...context.firstToolExclusions('gui', ['*'])], ['*']);
});
test('explicit scope excludes alternate command and file tools', () => {
  const allowed = (request, tool) => !context.excludedTaskTools(request).includes(tool);
  for (const name of ['run_terminal','run_shell','background','relay_round']) {
    assert.equal(allowed('No terminal', name), false);
  }
  for (const name of ['grep_files','multi_edit','background','git_read']) {
    assert.equal(allowed('Use only GUI', name), false);
  }
  for (const name of ['capture_screen', 'app_state', 'watch_chat', 'read_window']) {
    assert.equal(allowed('Use file tools only', name), false);
  }
  assert.equal(allowed('Use file tools only', 'read_file'), true);
});
test('read-only shell pipelines count toward the loop limit', () => {
  for (const command of ['Get-ChildItem -Recurse | Select-String pattern','git status --short','Get-Item $f; (Get-Content $f | Measure-Object -Line).Lines']) {
    assert.ok(context.isObservationTool('run_terminal',{command}), command);
  }
  for (const command of ['cargo test','git commit -m test','dir > out.txt','Set-Content a.txt value']) {
    assert.ok(!context.isObservationTool('run_shell',{command}), command);
  }
});
test('approval cards make the home folder and relative paths explicit', () => {
  assert.equal(context.approvalPath('.'), 'Home');
  assert.equal(context.approvalPath('~/src'), 'Home/src');
  assert.equal(context.approvalPath('D:/src'), 'D:/src');
});

test('automatic recall respects tool scope and passes matching notes as background', async () => {
  const calls = [];
  const code = section('function personalMemoryAllowed(', 'function learningPrompt(') + '(async () => {' + section("let recalled = '';", 'window.orbitStepNo = 0;') +
    'const rules = []; ' + section('if (recalled) rules.push(', 'if (isWeatherRequest) rules.push(') + 'return rules; })()';
  const run = options => vm.runInNewContext(code, {
    learning: {memoryEnabled:true}, incognitoChat:false, noTools: false, excludedTools: [], currentRequest: 'Could Orbit rebuild?', generation: 3,
    invoke: async (name, payload) => {
      calls.push([name, payload.name, JSON.parse(payload.arguments), payload.turnId]);
      return '#8: Close Orbit before rebuilding.';
    }, ...options
  });
  for (const options of [{learning:{memoryEnabled:false}}, {incognitoChat:true}, {noTools:true}, {excludedTools:['memory']}]) {
    assert.equal((await run(options)).length, 0);
  }
  assert.equal(calls.length, 0);
  const rules = await run({});
  assert.deepEqual(calls, [['execute_agent_tool', 'memory', {action:'recall', query:'orbit rebuild'}, 3]]);
  assert.match(rules[0], /background facts.*\n#8: Close Orbit/);
  assert.match(rules[1], /only after memory confirms success/);
  for (const invoke of [async () => 'No matching memories.', async () => {throw Error('offline');}]) {
    assert.equal((await run({invoke})).length, 1);
  }
});

test('window approval distinguishes a field edit from a submission', () => {
  vm.runInContext(section('function toolTitle(', 'function createToolGroup('), context);
  const card = (name, args) => context.toolTitle({function:{name,arguments:JSON.stringify(args)}});
  assert.equal(card('read_window', {}).detail, 'Foreground window');
  const args = {window_title:'Orders',control_name:'Reference',text:'Example'};
  const edit = card('set_window_text', args);
  assert.match(edit.detail, /Orders\nField: Reference\nSubmit: No\n\nExample/);
  assert.match(edit.warning, /without submitting/);
  assert.match(card('set_window_text', {...args,submit:true}).warning, /submits them/);
});

test('history is opt-in and excludes incognito chats and raw memory data', () => {
  assert.match(src, /let saveHistory = false/);
  assert.match(src, /let learning = \{ memoryEnabled: false/);
  let writes = 0;
  const state = {incognitoChat:false, saveHistory:false, currentChatId:'a', chats:[],
    persistHistory:()=>writes++, orbitTitleOf:s=>s, messages:[
      {role:'system',content:'private prompt'}, {role:'user',content:'hello'},
      {role:'assistant',tool_calls:[{id:'m',function:{name:'memory',arguments:'private query'}}]},
      {role:'tool',tool_call_id:'m',content:'private result'}]};
  vm.runInNewContext(section('function saveCurrentChat()', 'function renderHistory()'), state);
  state.saveCurrentChat();
  state.saveHistory = state.incognitoChat = true;
  state.saveCurrentChat();
  assert.equal(writes, 0);
  state.incognitoChat = false;
  state.saveCurrentChat();
  assert.equal(writes, 1);
  assert.equal(state.chats[0].title, 'hello');
  assert.doesNotMatch(JSON.stringify(state.chats), /private/);
  assert.equal(state.messages.at(-1).content, 'private result');
});

test('reuse prior context within a turn while refreshing tool results', async () => {
  let calls = 0;
  const state = {messages:[{role:'system'}, {role:'user',content:'check'}],
    conversationGeneration:1, withEarlierTurns:user=>user, recentConversation:async()=>{calls++; return [];}};
  vm.runInNewContext(section('async function recentAgentContext(', 'function isLocalEndpoint('), state);
  const cache = {};
  await state.recentAgentContext(1, '', 1, cache);
  state.messages.push({role:'tool',content:'fresh'});
  assert.equal((await state.recentAgentContext(1, '', 1, cache)).at(-1).content, 'fresh');
  assert.equal(calls, 1);
  state.conversationGeneration++;
  await assert.rejects(state.recentAgentContext(1, '', 1, cache), /Conversation changed/);
});
