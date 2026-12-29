const host=window.chrome.webview;
const post=(type,fields={})=>host.postMessage({type,...fields});
const modal=$('#modal'), tray=$('#tray'),collection=$('#collection');
const config={lang:'en',mode:'balanced',reduced:matchMedia('(prefers-reduced-motion:reduce)').matches,history:true,autoUpdates:true,quality:90,bitrate:192,height:0,scale:100};
let queue=[],historyRows=[],running=false,cancel=false,active=null,folder='',page='convert',source='mp4',preferred={mp4:'mkv'},filter='',nativeDrag=false,hidden=false,toastTimer;
let routes=Object.create(null),kinds=Object.create(null);
const fluid=new FerroFluid($('#fluid'));
function save(){post('save',{config:{...config,historyRows:config.history?historyRows:[]}})}
function toast(msg,error=false){
 const el=$('#toast');el.textContent=msg;el.classList.toggle('err',error);el.classList.add('show');
 clearTimeout(toastTimer);toastTimer=setTimeout(()=>el.classList.remove('show'),error?4800:2500)
}
function setMotion(){
 document.body.classList.toggle('reduced',config.reduced);
 document.body.classList.toggle('minimal',config.mode==='minimal');
 document.body.classList.toggle('still',hidden||document.hidden);
 fluid.set({mode:config.mode,reduced:config.reduced,hidden:hidden||document.hidden||page!=='convert'});
}
function eventFX(name){
 fluid.pulse(name);
 if(config.reduced||config.mode==='minimal'||hidden||page!=='convert')return;
 const glow=$('#fieldWake');
 glow.getAnimations().forEach(a=>a.cancel());
 glow.animate([{opacity:0,scale:.64},{opacity:name==='error'?.5:1,scale:.93,offset:.23},{opacity:0,scale:1.28}],{duration:name==='error'?480:880,easing:'ease-out'});
 if(name==='start'){
  const ring=document.createElement('div');ring.className='energy';document.body.append(ring);
  setTimeout(()=>ring.remove(),740);
 }
 if(['start','add','format','complete'].includes(name)){
  document.body.classList.add('wave');setTimeout(()=>document.body.classList.remove('wave'),1150)
 }
}
function tip(k){return `title="${esc(tr(k))}" aria-label="${esc(tr(k))}"`}
function icon(k,a,t,extra=''){return `<button class="icon" data-act="${a}" ${tip(t)} ${extra}>${I(k)}</button>`}
function soft(k,a,t,extra=''){return `<button class="soft" data-act="${a}" ${extra}>${k?I(k):''}<span class="ellipsis">${esc(tr(t))}</span></button>`}
const options=()=>({quality:config.quality,scale:config.scale,height:config.height,bitrate:config.bitrate});
const ready=()=>queue.filter(r=>r.status==='ready'||r.status==='error');
const formats=(ext,row)=>[...new Set([...(routes[ext]||[]),'zip','b64','hex'])].filter(t=>t!==ext&&(!row?.outline||!['ttf','otf'].includes(t)||t===row.outline));
function common(rows){
 if(!rows.length)return [];
 const first=formats(rows[0].ext,rows[0]);
 return rows.slice(1).reduce((a,r)=>{const set=new Set(formats(r.ext,r));return a.filter(t=>set.has(t))},first)
}
function initialTarget(ext,r){
 const list=formats(ext,r);
 return [preferred[ext],r?.target].find(t=>list.includes(t))||list[0]
}
function localize(){
 document.documentElement.lang=config.lang;
 $$('[data-t]').forEach(el=>el.textContent=tr(el.dataset.t));
 $$('[data-tip]').forEach(el=>{el.title=tr(el.dataset.tip);el.setAttribute('aria-label',el.title)});
 $$('[data-i]').forEach(el=>el.innerHTML=I(el.dataset.i));
 $('nav').setAttribute('aria-label',english()?'Main menu':'Головне меню')
}
function dial(id,text,ic){
 const el=$('#'+id);
 if(el.dataset.value!==text||el.dataset.icon!==ic){
  el.innerHTML=`<span class="new ${text.length>5?'long':''}">${I(ic)}<span class="ellipsis">${esc(text)}</span>${I('down')}</span>`;
  el.dataset.value=text;el.dataset.icon=ic
 }
 el.title=tr(id==='from'?'input':'output')+' · '+text;
 el.setAttribute('aria-label',el.title)
}
function dials(){
 const scoped=queue.filter(r=>!source||r.ext===source);
 const edit=scoped.filter(r=>['ready','error'].includes(r.status));
 const choices=new Set((edit.length?edit:scoped).map(r=>r.target));
 const now=choices.size===1?[...choices][0]:choices.size?null:source?initialTarget(source):'';
 dial('from',source?label(source):tr('automatic'),source?kind(source):'auto');
 dial('to',now===null?tr('mixed'):now?label(now):tr('automatic'),now?kind(now):'auto');
}
function fileRow(r,detailed=false){
 const ok=r.status==='ok',busy=r.status==='active',bad=r.status==='error';
 const help=ok?notice(r.note):bad?notice(r.error):hint(r.ext,r.target);
 const status=ok?`<button class="done" data-act="open" ${tip('open')}>${I('check')}<span>${tr('open')}</span></button>`:
  bad?`<button class="bad" data-act="detail" title="${esc(help)}">${I('info')}<span class="ellipsis">${tr('error')}</span></button>`:
  busy?`<div class="meter ${r.progress==null?'infinite':''}" role="progressbar" aria-label="${tr('processing')}" ${r.progress==null?'':'aria-valuenow="'+r.progress+'"'}><b style="${r.progress==null?'':'width:'+r.progress+'%'}"></b></div><p>${r.progress==null?'…':r.progress+'%'}</p>`:
  `<span class="waiting ellipsis">${tr(running?'pending':'ready')}</span>`;
 const more=detailed&&help?`<div class="more ${bad?'danger':''}">${esc(help)}</div>`:'';
 return `<div class="item ${ok?'ok':''} ${r.new?'new':''}" data-id="${r.id}">
  <button class="cell" data-act="${ok?'open':busy||bad?'detail':'edit'}" title="${esc((ok?r.output:r.path)+(help?'\n'+help:''))}">${I(kind(r.ext))}<span class="ellipsis">${esc(r.name)}</span></button>
  <span class="bytes ellipsis" title="${ok?bytes(r.bytes):bytes(r.size)}">${bytes(r.size)}</span>
  <span class="pair"><span class="ellipsis">${esc(label(r.ext))}</span>${I('arrow')}<button class="target" data-act="target" ${tip('output')} ${busy?'disabled':''}>${esc(label(r.target))}</button></span>
  <div class="timing">${status}</div>
  ${ok?icon('folder','show','show'):busy?'<span class="icon"></span>':icon('sliders','edit','item')}
  ${busy?icon('stop','cancel','cancel'):icon('close','remove','remove')}
  ${more}</div>`
}
function logRow(r,index){
 const name=r.path.split(/[\\/]/).pop();
 return `<div class="item historyItem" data-index="${index}"><button class="cell" data-act="open" title="${esc(r.path)}">${I(kind(r.target))}<span class="ellipsis">${esc(name)}</span></button>
 <span class="bytes">${bytes(r.size)}</span><span class="pair">${esc(label(r.ext))}${I('arrow')}${esc(label(r.target))}</span>
 <time>${new Date(r.time).toLocaleString(english()?'en-GB':'uk-UA',{dateStyle:'medium',timeStyle:'short'})}</time>
 ${icon('open','open','open')}${icon('folder','show','show')}</div>`
}
function saveFolder(){
 return `<button class="soft" data-act="folder" title="${esc(tr('folder')+' · '+(folder||tr('beside')))}" ${running?'disabled':''}>${I('folder')}<span class="ellipsis">${esc(folder||tr('beside'))}</span>${I('down')}</button>`
}
function renderScroll(container,markup,follow){
 const prev=container.querySelector('.scroll')?.scrollTop||0;
 container.innerHTML=markup;
 const sc=container.querySelector('.scroll');
 if(!sc)return;
 sc.scrollTop=follow==='end'?sc.scrollHeight:prev;
 if(follow==='active'&&active){
   const row=sc.querySelector('[data-id="'+active.id+'"]');
   if(row)row.scrollIntoView({block:'nearest',behavior:config.reduced?'instant':'smooth'})
 }
}
function render(follow){
 $('#count').textContent=queue.length;
 $('#count').hidden=!queue.length;
 $('#quickFolder').hidden=!queue.length;
 $('#quickFolder').disabled=running;
 $('#quickFolder').title=tr('folder')+' · '+(folder||tr('beside'));
 $('#quickFolder').setAttribute('aria-label',tr('folder'));
 const summary=$('#summary');
 summary.innerHTML=`<svg viewBox="0 0 24 24" fill="none" stroke="url(#bolt)" stroke-width="1.6"><linearGradient id="bolt" x1="0" x2=".3" y1="0" y2="1"><stop stop-color="#efebf1"/><stop offset=".48" stop-color="#fa0c23"/><stop offset="1" stop-color="#cbccd3"/></linearGradient><path d="${shapes.bolt}"/></svg>${fileCount(queue.length)}<i></i>${bytes(queue.reduce((v,r)=>v+r.size,0))}`;
 summary.title=tr('toQueue');
 const left=ready();
 const main=$('#convert');main.disabled=running&&cancel;
 let mode=running?(cancel?'cancelling':'cancel'):!queue.length?'run':!left.length?'finish':left.every(r=>r.status==='error')?'retry':'run';
 main.innerHTML=`<span class="${running?'cancel':''}">${tr(mode)}</span>${I(running?'stop':mode==='finish'?'check':'arrow')}`;
 main.title=queue.length?tr(mode)+' (Ctrl+Enter)':tr('addTitle');
 if(page==='convert'){
   dials();
   renderScroll(tray,queue.length?`<section class="glass"><div class="scroll">${queue.map(r=>fileRow(r)).join('')}</div></section>`:`<div class="saveEmpty">${saveFolder()}</div>`,follow)
 }else{
   const log=page==='history',rows=log?historyRows:queue;
   let controls=log?rows.length?soft('trash','clearHistory','clearHistory'):'':`${left.length>1?soft('convert','all','all'):''}${queue.length?soft('trash','clear','clear',running?'disabled':''):''}${soft('add','add','add')}`;
   let empty=`<section class="empty">${I(log?'history':'queue')}<h2>${tr(!log?'empty':config.history?'none':'historyOff')}</h2><small>${tr(!log?'emptyHelp':config.history?'noneHelp':'historyHint')}</small>${!log?'':config.history?soft('add','add','add'):soft('settings','settings','settings')}</section>`;
   let body=rows.length?(log?rows.map(logRow):rows.map(r=>fileRow(r,true))).join(''):empty;
   renderScroll(collection,`<div class="listHead between"><h1>${tr(page)}</h1><div class="row">${controls}</div></div><div class="scroll">${body}</div>${log?'':`<div class="listFoot between">${saveFolder()}${soft('sliders','batch','batch')}</div>`}`,follow)
 }
 for(const r of queue)r.new=false
}
function go(p){
 if(modal.open)dismiss();
 page=p;document.body.dataset.page=page;
 for(const b of $$('nav button')){b.classList.toggle('on',b.dataset.nav===p);b.setAttribute('aria-current',b.dataset.nav===p?'page':'false')}
 if(p==='convert'){collection.hidden=true;collection.innerHTML='';$('#converter').inert=false}
 else{collection.hidden=false;$('#converter').inert=true;tray.innerHTML=''}
 if(!config.reduced){
  let target=p==='convert'?$('#converter'):collection;
  target.animate([{opacity:.23,translate:'0 6px'},{opacity:1,translate:'0 0'}],{duration:255,easing:'cubic-bezier(.19,1,.22,1)'})
 }
 setMotion();render('active')
}
function chooseFiles(){
 post('pick',{from:filter,to:filter?initialTarget(filter):''})
}
function updateTarget(row,t){
 if(row.status==='active')return;
 row.target=t;row.status='ready';row.error=row.output=row.note='';row.progress=null
}
function start(){
 if(running)return stopRun();
 if(!queue.length)return chooseFiles();
 if(!ready().length){post('forget');queue=[];source=filter||'mp4';go('convert');return}
 for(const row of ready()){row.status='ready';row.error=''}
 cancel=false;running=true;document.body.classList.add('busy');eventFX('start');next()
}
function stopRun(){
 if(!running||cancel)return;
 cancel=true;post('stop');eventFX('cancel');fluid.set({busy:false,progress:null});document.body.classList.remove('busy');render()
}
function next(){
 const row=queue.find(r=>r.status==='ready');
 if(cancel||!row){
  active=null;running=false;
  document.body.classList.remove('busy');fluid.set({busy:false,progress:null});
  render();
  if(cancel)toast(tr('cancelled'));
  else if(queue.some(r=>r.status==='error'))toast(tr('failed'),true);
  else{eventFX('complete');toast(tr('complete'))}
  return
 }
 active=row;row.status='active';row.progress=null;
 fluid.set({busy:true,progress:null});render('active');
 post('convert',{id:row.id,target:row.target,options:row.options})
}
function progress(m){
 if(!active||active.id!==m.id||!Number.isFinite(m.value)||cancel)return;
 let p=active.progress=Math.max(0,Math.min(100,Math.round(m.value)));
 fluid.set({progress:p/100});
 const meter=$('.meter');if(!meter)return;
 meter.classList.remove('infinite');
 meter.setAttribute('aria-valuenow',p);
 meter.firstElementChild.style.width=p+'%';meter.nextElementSibling.textContent=p+'%'
}
function result(m){
 const r=active;
 if(!r||r.id!==m.id)return;
 if(m.cancelled){r.status='ready';cancel=true}
 else if(m.error){r.status='error';r.error=m.error;eventFX('error')}
 else{
  r.status='ok';r.note=m.note;r.output=m.path;r.bytes=m.size;
  if(config.history){
   historyRows.unshift({ext:r.ext,target:r.target,path:m.path,size:m.size,time:Date.now()});historyRows.length=Math.min(historyRows.length,100);
   save()
  }
  if(queue.some(item=>item.status==='ready'))fluid.pulse('complete')
 }
 if(modal.open&&editing?.status==='active')dismiss();
 next()
}
let lastDrop;
function receive(rows){
 let count=0,first,hasQueue=!!queue.length;
 for(const r of rows){
  let target=initialTarget(r.ext,r);
  if(queue.some(item=>item.path===r.path&&item.status!=='ok'&&item.target===target)){post('forget',{id:r.id});continue}
  if(!first)first=r;
  queue.push({...r,status:'ready',options:options(),target,new:true});count++
 }
 if(!count)return toast(tr('duplicate'));
 if(!hasQueue||!running)source=first.ext||'';
 if(modal.open)dismiss();
 if(page==='history')go('convert');
 absorb(count>1?fileCount(count):first.name);
 eventFX('add');render('end')
}
function removeRow(row){
 if(!row||row.status==='active')return;
 const el=$('[data-id="'+row.id+'"]');
 post('forget',{id:row.id});
 queue=queue.filter(r=>r!==row);
 if(!queue.some(r=>r.ext===source))source=queue[0]?.ext||filter||'mp4';
 eventFX('remove');
 if(config.reduced||!el)return render();
 el.style.pointerEvents='none';
 el.animate([{opacity:1,scale:'1 1'},{opacity:0,scale:'.91 .03'}],{duration:180,easing:'ease-in',fill:'forwards'}).finished.then(()=>render()).catch(()=>{})
}
function absorb(name){
 let point=lastDrop;lastDrop=null;
 if(page!=='convert'||config.reduced||config.mode==='minimal')return;
 const el=document.createElement('div');el.className='absorb';
 el.innerHTML=I('doc')+'<span class="ellipsis">'+esc(name)+'</span>';document.body.append(el);
 const w=innerWidth/2-el.offsetWidth/2,h=innerHeight*.44-el.offsetHeight/2;
 const x=point?.x??innerWidth*.5,y=point?.y??innerHeight*.29;
 el.animate([{transform:`translate(${x-el.offsetWidth/2}px,${y-el.offsetHeight/2}px) scale(.8)`,opacity:.4},{opacity:1,offset:.22},{transform:`translate(${w}px,${h}px) scale(.05)`,opacity:0}],{duration:410,easing:'cubic-bezier(.3,.2,.34,1)',fill:'both'}).finished.finally(()=>el.remove())
}
