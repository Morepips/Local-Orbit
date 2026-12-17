'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const src = fs.readFileSync(__dirname + '/../frontend/app.js','utf8');
const part = (a,b) => src.slice(src.indexOf(a),src.indexOf(b,src.indexOf(a)));
const ctx = vm.createContext({});
vm.runInContext(part('const starterSkills =','function loadLearning')+
 part('const skillStopWords','function isGeneralFantasyRanking')+
 part('const desktopActions =','async function invokeWithTimeout')+
 part('function buildTurnLedger','async function recentAgentContext')+
 'this.skills=starterSkills; this.old=previousDefaults;',ctx);
for (const [request,expected] of [
 ['Debug a crash then fix the code and run tests',['Troubleshooting','Focused task completion','Careful file edits']],
 ['Benchmark slow mouse clicks',['Performance checks','Desktop recovery']],
 ['Find all files across the codebase',['Project search','Focused task completion']],
 ['Research the latest news',['Public web research']],
 ['Read my clipboard',['Clipboard command runner']],
 ['Preview a relay',['Chat relay']],
 ['Write a poem about mountains',[]],['Find a restaurant',[]]
]) test(request,()=>{
 const selected=Array.from(ctx.selectRelevantSkills(request,ctx.skills,5000),item=>item.split('\n')[0].slice(3));
 assert.deepEqual(selected.sort(),expected.sort());
});
test('unchanged defaults migrate, edits, disabled flags and removals survive',()=>{
 const {skills}=ctx.mergeStarterSkills({removed:['Project search']},[
 {name:'Desktop recovery',active:false,instructions:ctx.old.get('Desktop recovery')},
 {name:'Troubleshooting',active:true,instructions:'Custom'},
 ]);
 assert.equal(skills[0].instructions,ctx.skills[0].instructions);
 assert.equal(skills[0].active,false);
 assert.equal(skills[1].instructions,'Custom');
 assert.ok(!skills.some(s=>s.name==='Project search'));
 assert.equal(ctx.mergeStarterSkills({},Array.from({length:30},(_,i)=>({name:'x'+i}))).skills.length,30);
});
test('custom skills retain keyword matching and budget',()=>{
 const active=[{name:'Piano',instructions:'Arrange piano chords'}];
 assert.equal(ctx.selectRelevantSkills('Piano',active,60).length,1);
 assert.equal(ctx.selectRelevantSkills('Piano',active,4).length,0);
});
const call=(name,args,id='a')=>({id,function:{name,arguments:JSON.stringify(args)}});
const button=call('click_ui_element',{window_title:'Calc',control_type:'Button',name:'One'});
const field=title=>call('type_text',{target_name:'Amount',window_title:title});
test('batch stays in one window and stops on failure or ambiguity',()=>{
 const ok=ctx.canContinueGroundedDesktopBatch;
 assert.ok(ok([button,button],1,true));
 assert.ok(!ok([button,button],1,false));
 assert.ok(!ok(Array(7).fill(button),6,true));
 assert.ok(!ok([button,field('Other')],1,true));
 assert.ok(ok([button,field('Calc')],1,true));
 assert.ok(!ok([field('Calc'),call('hotkey',{keys:['ctrl','enter']})],1,true));
 assert.ok(!ok([button,call('click_mouse',{x:4,y:5})],1,true));
});
test('explicit mixed scope keeps files and desktop, blocks shell and web',()=>{
 const banned=ctx.excludedTaskTools('Use only file tools and GUI');
 for(const name of ['run_terminal','run_shell','search_web','relay_round'])assert.ok(banned.includes(name));
 for(const name of ['read_file','click_mouse'])assert.ok(!banned.includes(name));
});
test('long histories distinguish failed, skipped and uncertain actions',()=>{
 const trace=[];
 const outcomes=['Not run. Read limit reached.', 'Tool error: failed','User denied this action.','Stopped by user.', 'Verified'];
 for(let i=0;i<105;i++)trace.push({tool_calls:[call('edit_file',{path:'sample'+i},i)]},{role:'tool',tool_call_id:i,content:outcomes[i%5]});
 const log=ctx.buildTurnLedger(trace);
 for(const row of ['65 earlier omitted','sample100 -> NOT RUN','sample101 -> FAILED','sample102 -> NOT RUN','sample103 -> UNVERIFIED','sample104 -> ok'])assert.ok(log.includes(row),row);
});
function overlay(reduce=false) {
 const handlers={},frames=new Map(),timers=new Map();
 let id=0;
 function node(){
  return {hidden:false,style:{},classList:{toggle(){}},animations:[],animate(keys,options){
   const a={keys,options,cancel(){this.cancelled=true}};
   this.animations.push(a);return a;
  }};
 }
 const pointer=node(),trace=node();
 const env={document:{getElementById:k=>k==='pointer'?pointer:k==='cursor-trace'?trace:node(),querySelector:node},
  window:{matchMedia:()=>({matches:reduce}),__TAURI__:{webviewWindow:{getCurrentWebviewWindow:()=>({label:'A'})},core:{invoke(){}},event:{listen:(k,f)=>handlers[k]=f}}},
  requestAnimationFrame:f=>{frames.set(++id,f);return id},cancelAnimationFrame:k=>frames.delete(k),
  setTimeout:f=>{timers.set(++id,f);return id},clearTimeout:k=>timers.delete(k)};
 vm.runInNewContext(fs.readFileSync(__dirname+'/../frontend/mouse-overlay.js','utf8'),env);
 return {pointer,trace,frames,timers,send:(name,payload)=>handlers['mouse-overlay:'+name]({payload}),paint:()=>{for(const f of [...frames.values()])f();frames.clear()}};
}
test('500 moves coalesce into one frame and one timeout',()=>{
 const o=overlay();
 for(let x=1;x<=500;x++)o.send('motion',{x:x/1000,y:.25,target:'A'});
 assert.equal(o.frames.size,1);o.paint();
 assert.equal(o.trace.style.left,'50%');assert.equal(o.trace.style.top,'25%');
 assert.equal(o.timers.size,1);[...o.timers.values()][0]();assert.ok(o.trace.hidden);
});
test('rapid clicks clear pending motion and keep a single pulse',()=>{
 const o=overlay();
 o.send('motion',{x:.2,y:.4,target:'A'});
 for(let i=0;i<100;i++)o.send('pointer',{x:.7,y:.8,phase:'click',target:'A'});
 o.paint();assert.ok(o.trace.hidden);
 const active=o.pointer.animations.filter(a=>!a.cancelled);
 assert.equal(active.length,1);assert.equal(active[0].options.duration,200);
 assert.equal(o.pointer.style.left,'70%');assert.equal(o.pointer.style.top,'80%');
 o.send('update',{active:false});assert.ok(active[0].cancelled);
});
test('monitor transitions and Stop cancel queued paint',()=>{
 const o=overlay();
 for(const [event,data] of [['motion',{target:'B'}],['update',{active:false}]]){
  o.send('motion',{x:.2,y:.3,target:'A'});o.send(event,data);o.paint();
  assert.ok(o.trace.hidden);
 }
 o.send('pointer',{x:.5,y:.1,phase:'click',target:'B'});assert.equal(o.pointer.animations.length,0);
});
test('reduced motion suppresses travel and zoom',()=>{
 const o=overlay(true);
 o.send('motion',{x:.2,y:.3,target:'A'});o.paint();assert.ok(o.trace.hidden);
 o.send('pointer',{x:.5,y:.1,phase:'click',target:'A'});
 assert.ok(o.pointer.animations[0].keys.every(k=>!k.transform.includes('scale')));
});
for (const rounds of [6,9,40]) test('preserve protocol and source history at '+rounds+' rounds',async()=>{
 const messages=[{role:'system',content:'Rules'},{role:'user',content:'Check project'}];
 for(let i=0;i<rounds;i++)messages.push({role:'assistant',tool_calls:[call('read_file',{path:'item'+i},i)]},{role:'tool',tool_call_id:i,content:'x'.repeat(12000)});
 const env={messages,conversationGeneration:4,recentConversation:async()=>'',withEarlierTurns:u=>u};
 vm.runInNewContext(part('function buildTurnLedger','function isLocalEndpoint'),env);
 const result=await env.recentAgentContext(1,'',4);
 assert.equal(result.length,10);
 for(let i=2;i<10;i+=2)assert.equal(result[i].tool_calls[0].id,result[i+1].tool_call_id);
 assert.equal(result.at(-1).content.includes('Real tool actions'),rounds>8);
 assert.equal(messages.at(-1).content.length,12000);
 await assert.rejects(env.recentAgentContext(1,'',3),/Conversation changed/);
});
test('returning to Orbit only guards Send after a file picker', () => {
  const code = fs.readFileSync(__dirname + '/../frontend/attachments.js','utf8');
  const start = code.indexOf('let picking = false');
  const end = code.indexOf("picker.addEventListener('change', () =>", start);
  assert.ok(start >= 0 && end > start);
  let now = 1000;
  const events = () => ({addEventListener(name, fn) { this[name] = fn; }});
  const window = events(), picker = events();
  vm.runInNewContext(code.slice(start,end), {window, picker, document: events(), Date:{now:()=>now}});
  window.focus();
  assert.equal(window.orbitPickerGuard(), false);
  picker.click();
  assert.equal(window.orbitPickerGuard(), true);
  window.focus();
  assert.equal(window.orbitPickerGuard(), true);
  now += 810;
  window.focus();
  assert.equal(window.orbitPickerGuard(), false);
  picker.click();
  picker.cancel();
  assert.equal(window.orbitPickerGuard(), true);
});
