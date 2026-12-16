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
  assert.equal(allowed('Use file tools only', 'capture_screen'), false);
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
