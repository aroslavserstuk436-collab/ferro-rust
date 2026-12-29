document.addEventListener('click',e=>{
 const b=e.target.closest('button');if(!b||b.disabled)return;
 const d=b.dataset,id=b.closest('[data-id]')?.dataset.id,index=b.closest('[data-index]')?.dataset.index;
 const row=id?queue.find(r=>r.id===id):null;
 if(d.win){post('window',{action:d.win});return}
 if(d.nav)return go(d.nav);
 if('choice'in d)return formatAction?.(d.choice);
 switch(d.act){
 case 'add':chooseFiles();break;
 case 'settings':settings();break;
 case 'checkUpdate':checkUpdate();break;
 case 'batch':editor();break;
 case 'dismiss':dismiss();break;
 case 'preferences':applyPreferences();break;
 case 'edit':editor(row);break;
 case 'fix':{const f=editing;dismiss();editor(f);break}
 case 'editApply':editApply();break;
 case 'detail':detail(row);break;
 case 'convert':start();break;
 case 'cancel':stopRun();break;
 case 'from': case 'to': case 'target': case 'all':choose(b,d.act,row);break;
 case 'folder':outputFolder();break;
 case 'reset':dismiss();post('resetFolder');break;
 case 'browse':dismiss();post('folder');break;
 case 'clearHistory':case 'clear':confirmClear(d.act==='clearHistory');break;
 case 'discardHistory':historyRows=[];save();dismiss();render();break;
 case 'discard':post('forget');queue=[];source=filter||'mp4';eventFX('remove');dismiss();render();break;
 case 'remove':removeRow(row);break;
 case 'open':case 'show':{
  const path=row?row.output:historyRows[index]?.path;
  if(path)post(d.act,{path});break
 }
 }
});
modal.addEventListener('cancel',e=>{e.preventDefault();dismiss()});
modal.addEventListener('pointerdown',e=>{if(e.target===modal){
 const r=modal.getBoundingClientRect();if(e.clientX<r.left||e.clientX>r.right||e.clientY<r.top||e.clientY>r.bottom)dismiss()
}});
$('#caption').addEventListener('mousedown',e=>{if(!nativeDrag&&e.button===0&&!e.target.closest('button,nav'))post('window',{action:'drag'})});
$('#caption').addEventListener('dblclick',e=>{if(!nativeDrag&&!e.target.closest('button,nav'))post('window',{action:'max'})});
document.addEventListener('keydown',e=>{
 if(modal.open){
  if(!$('.choices'))return;
  const list=$$('.opt'),index=list.indexOf(e.target);
  if(e.key==='Enter'&&e.target.id==='lookup'){e.preventDefault();list[0]?.click()}
  if(['ArrowDown','ArrowUp','ArrowRight','ArrowLeft'].includes(e.key)){
    if(index<0&&e.key!=='ArrowDown')return;
    const delta={ArrowDown:3,ArrowUp:-3,ArrowRight:1,ArrowLeft:-1}[e.key];
    const next=index<0?0:index+delta;e.preventDefault();
    if(next<0)$('#lookup').focus();else list[Math.min(list.length-1,next)]?.focus()
  }
  return
 }
 if(e.ctrlKey){
  const keys={KeyO:chooseFiles,Enter:start,Digit1:()=>go('convert'),Digit2:()=>go('queue'),Digit3:()=>go('history'),Comma:settings,KeyL:()=>choose($('#to'),'to')};
  if(keys[e.code]){e.preventDefault();keys[e.code]()}
 }else if(e.key==='Escape'){if(running)stopRun();else if(page!=='convert')go('convert')}
});
let depth=0;
function drag(on){
 document.body.classList.toggle('dragging',on);fluid.set({drag:on});
 $('#dropTitle').textContent=tr(on?'release':'drop');$('#dropSub').textContent=tr(on?'releaseHint':'orClick');
 if(!on)depth=0
}
window.addEventListener('dragenter',e=>{
 e.preventDefault();
 if(!e.dataTransfer.types.includes('Files'))return;
 if(++depth===1){if(modal.open)dismiss();if(page!=='convert')go('convert');drag(true)}
});
window.addEventListener('dragover',e=>{e.preventDefault();e.dataTransfer.dropEffect='copy';fluid.pointer(e.clientX/innerWidth,e.clientY/innerHeight)});
window.addEventListener('dragleave',e=>{e.preventDefault();if(--depth<=0)drag(false)});
window.addEventListener('drop',e=>{
 e.preventDefault();drag(false);fluid.pointer(-1,-1);
 if(e.dataTransfer.files.length){
  lastDrop={x:e.clientX,y:e.clientY};
  host.postMessageWithAdditionalObjects({type:'drop'},Array.from(e.dataTransfer.files))
 }
});
document.addEventListener('pointermove',e=>{
 const b=e.target.closest('button');
 if(config.reduced)return;
 if(b&&!b.disabled){
  const r=b.getBoundingClientRect();b.style.setProperty('--x',e.clientX-r.left+'px');b.style.setProperty('--y',e.clientY-r.top+'px')
 }
 if(page!=='convert'||modal.open||config.mode==='minimal')return;
 fluid.pointer(e.clientX/innerWidth,e.clientY/innerHeight);
});
$('#well').addEventListener('pointerenter',()=>fluid.set({hover:true}));
$('#well').addEventListener('pointerleave',()=>fluid.set({hover:false}));
document.documentElement.addEventListener('pointerleave',()=>fluid.pointer(-1,-1));
window.addEventListener('blur',()=>{fluid.pointer(-1,-1);fluid.set({hover:false});if(depth)drag(false)});
window.addEventListener('resize',()=>{if(anchor)place()});
document.addEventListener('visibilitychange',setMotion);
window.addEventListener('pagehide',()=>fluid.dispose());
host.addEventListener('message',({data:m})=>{
 switch(m.type){
 case 'init':
  routes=Object.assign(Object.create(null),m.catalog.routes);kinds=Object.assign(Object.create(null),m.catalog.kinds);
  for(const k of Object.keys(config))if(m.config[k]!=null)config[k]=m.config[k];
  historyRows=m.config.historyRows||[];folder=m.folder;nativeDrag=m.nativeDrag;
  appVersion=m.version||'';
  localize();setMotion();render();break;
 case 'add':receive(m.rows);break;
 case 'update':receiveUpdate(m);break;
 case 'folder':folder=m.folder;save();render();toast(tr('folder')+' · '+(folder||tr('beside')));break;
 case 'progress':progress(m);break;
 case 'result':result(m);break;
 case 'visibility':{
  hidden=m.hidden;document.body.classList.toggle('max',m.maximized);
  const max=$('[data-win=max]');max.dataset.i=max.dataset.tip=m.maximized?'restore':'max';
  max.innerHTML=I(max.dataset.i);max.title=tr(max.dataset.tip);max.setAttribute('aria-label',max.title);
  setMotion();break
 }
 case 'warn':toast(notice(m.text),true);break
 }
});
post('ready');
