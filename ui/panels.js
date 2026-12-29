let editing=null,anchor=null,formatAction=null;
function dismiss(){
 anchor?.setAttribute('aria-expanded','false');
 anchor=null;editing=null;formatAction=null;
 if(modal.open)modal.close()
}
function dialog(title,body,button=null){
 if(modal.open)dismiss();
 anchor=button;
 if(button)button.setAttribute('aria-expanded','true');
 modal.className=button?'menu':'';
 modal.style.cssText='';
 modal.innerHTML=`<section class="dbody"><div class="dialogHead between"><h2 id="dialogTitle" class="ellipsis">${esc(title)}</h2>${icon('close','dismiss','close')}</div>${body}</section>`;
 modal.showModal();
 modal.scrollTop=0;
}
function place(){
 if(!anchor||!modal.open)return;
 const box=anchor.getBoundingClientRect(),w=modal.offsetWidth,choices=$('.choices');
 const below=innerHeight-box.bottom>=box.top;
 if(choices){
   const available=(below?innerHeight-box.bottom:box.top)-28;
   const chrome=modal.offsetHeight-choices.offsetHeight;
   choices.style.maxHeight=Math.max(90,Math.min(450,innerHeight*.44,available-chrome))+'px'
 }
 const h=modal.offsetHeight;
 let x=box.left+box.width*.5-w/2;
 let y=below?box.bottom+10:box.top-h-10;
 x=Math.max(12,Math.min(innerWidth-w-12,x));y=Math.max(14,Math.min(innerHeight-h-14,y));
 let origin=Math.round(Math.min(w,Math.max(0,box.left+box.width*.5-x)));
 modal.style.cssText=`left:${x}px;top:${y}px;--origin:${origin}px ${below?'0%':'100%'};`
}
function choose(anchorEl,mode,row){
 const from=mode==='from',batch=mode==='all',single=mode==='target';
 let scope=single?[row]:batch?ready():ready().filter(r=>!source||r.ext===source);
 let src=single?row.ext:source;
 if(!from&&!scope.length&&!src&&!batch)return choose($('#from'),'from');
 const targets=from?Object.keys(routes).sort():scope.length?common(scope):formats(src);
 const selected=from?source:scope.length?scope.every(r=>r.target===scope[0].target)?scope[0].target:null:initialTarget(src);
 let heading=tr(from?'input':batch?'all':'output');
 if(!from)heading+=' · '+(batch||!src?fileCount(scope.length):label(src));
 dialog(heading,`<label class="search">${I('search')}<input id="lookup" autocomplete="off" spellcheck="false" placeholder="${tr('formatSearch')}" aria-label="${tr('formatSearch')}" type="search"></label><div class="choices"></div>`,anchorEl);
 editing=row||null;
 const draw=()=>{
  let term=$('#lookup').value.trim().replace(/^\./,'').toLowerCase();
  let groups=new Map();
  const extList=from?['mp4','mov','mkv','mp3','wav','flac','png','jpg','webp','pdf','docx','xlsx',...targets]:targets;
  const used=new Set();
  for(const t of extList){
   if(used.has(t)||!targets.includes(t))continue;
   let category=(!from&&(['b64','hex'].includes(t)||t==='zip'&&kind(src)!=='archive'))?'others':kind(t);
   if(!(t.includes(term)||label(t).toLowerCase().includes(term)||tr(category).toLowerCase().includes(term)||t==='jpg'&&term==='jpeg'))continue;
   if(!groups.has(category))groups.set(category,[]);
   groups.get(category).push(t);used.add(t)
  }
  const box=$('.choices');
  let html=from&&!term?`<button class="opt wide ${!source?'chosen':''}" data-choice="">${I('auto')}${tr('autoHelp')}</button>`:'';
  const sorted=[...groups].sort(([g],[g2])=>Number(g2===kind(selected||src))-Number(g===kind(selected||src)));
  for(const [g,ts] of sorted)html+=`<h3>${tr(g)}</h3><div class="choicegrid">${ts.map(t=>`<button class="opt ${t===selected?'chosen':''}" title="${esc(from?label(t):hint(src,t)||label(t))}" data-choice="${t}">${label(t)}</button>`).join('')}</div>`;
  box.innerHTML=html||`<div class="noResults">${tr('noMatches')}</div>`;box.scrollTop=0
 };
 $('#lookup').oninput=()=>{draw();place()};draw();place();$('#lookup').focus();
 formatAction=t=>{
  if(from){
    filter=source=t;
    if(t&&!preferred[t])preferred[t]=initialTarget(t);
  }else{
    if(!single&&src&&!batch)preferred[src]=t;
    for(const r of scope){
      if(r.status==='active'||!queue.includes(r))continue;
      if(r.status!=='ok'||single)updateTarget(r,t);
    }
    if(!single&&scope.length>1)toast(tr('changed')+' · '+fileCount(scope.length))
  }
  dismiss();render();eventFX('format')
 }
}
function field(k,title,value,items,desc=''){
 const caption=`<span>${tr(title)}${desc?`<small>${tr(desc)}</small>`:''}</span>`;
 const control=items?`<select name="${k}">${items.map(([v,n])=>`<option value="${v}" ${value===v?'selected':''}>${n}</option>`).join('')}</select>`:`<input name="${k}" type="checkbox" class="switch" ${value?'checked':''}>`;
 return `<label class="field">${caption}${control}</label>`
}
function actions(act,label='save',left=''){
 return `<div class="actions">${left}${soft('','dismiss','cancel')}<button class="solid" data-act="${act}">${tr(label)}</button></div>`
}
function readForm(){
 let result={};
 for(const input of modal.querySelectorAll('[name]')){
  result[input.name]=input.type==='checkbox'?input.checked:!isNaN(+input.value)&&input.value!==''?Number(input.value):input.value
 }
 return result
}
let appVersion='',updateInfo=null;
function updateMessage(){
 const {state,version,percent}=updateInfo||{state:config.autoUpdates?'idle':'disabled'};
 const target=version&&['ready','downloading','installed'].includes(state)?'FERRO '+version+' · ':'';
 const progress=state==='downloading'?(percent==null?'…':' · '+percent+'%'):'';
 return target+tr('update_'+state)+progress
}
function renderUpdate(){
 const section=modal.querySelector('.updates');
 if(!section)return;
 const state=updateInfo?.state;
 const progress=section.querySelector('progress');
 const status=section.querySelector('[role=status]');
 const busy=state==='checking'||state==='downloading';
 status.textContent=updateMessage();
 status.classList.toggle('issue',['auth','blocked','failed','offline'].includes(state));
 section.querySelector('button').disabled=busy||state==='ready';
 progress.hidden=state!=='downloading'||updateInfo.percent==null;
 if(!progress.hidden)progress.value=updateInfo.percent
}
function receiveUpdate(m){
 if(!Object.hasOwn(copy,'update_'+m.state))return;
 const previous=updateInfo;
 updateInfo={state:m.state,version:m.version,percent:Number.isFinite(m.percent)?Math.max(0,Math.min(100,Math.round(m.percent))):null};
 if(modal.open){renderUpdate();return}
 const error=['auth','blocked','failed','offline'].includes(m.state);
 if(m.state==='ready'||m.state==='installed'){
   if(previous?.state!==m.state||previous?.version!==m.version)toast(updateMessage())
 }else if(m.manual&&(error||m.state==='latest'))toast(updateMessage(),error)
}
function checkUpdate(){
 receiveUpdate({state:'checking'});
 post('checkUpdate')
}
function settings(){
 dialog(tr('settings'),field('lang','language',config.lang,[['en','English'],['uk','Українська']])
  +field('mode','graphics',config.mode,[['ultra','Ultra'],['balanced','Balanced'],['minimal','Minimal']])
  +field('reduced','reduce',config.reduced,null,'reduceHelp')
  +field('history','keep',config.history,null,'keepHelp')
  +field('autoUpdates','autoUpdates',config.autoUpdates,null,'autoUpdatesHelp')
  +`<div class="updates between">
    <div class="grow"><b>FERRO ${esc(appVersion)}</b>
      <p role="status" aria-atomic="true"></p>
      <progress hidden max="100" aria-label="${tr('update_downloading')}"></progress>
    </div>
    ${soft('','checkUpdate','checkUpdate')}
  </div>`+actions('preferences'));
 renderUpdate();
}
function applyPreferences(){
 const wasAutomatic=config.autoUpdates;
 Object.assign(config,readForm());
 if(wasAutomatic!==config.autoUpdates&&!['checking','downloading','ready'].includes(updateInfo?.state))updateInfo=null;
 if(!config.history)historyRows=[];
 setMotion();save();dismiss();localize();render();
 toast(tr('saved'))
}
function editor(row=null){
 if(row?.status==='active')return;
 const opt=row?.options||config,cap=row?row.name:tr('batch');
 const targets=row?formats(row.ext,row):common(ready());
 const convertTo=row?row.target:'';
 const list=targets.map(t=>[t,label(t)]);
 if(!row)list.unshift(['',tr('preserve')]);
 dialog(cap,`<p class="description">${esc(row?(hint(row.ext,row.target)||label(row.ext)+' · '+bytes(row.size)):tr(ready().length?'modify':'defaults'))}</p>`
  +(targets.length?field('target','output',convertTo,list):'')
  +field('quality','quality',opt.quality,[55,75,85,90,95,100].map(v=>[v,v+'%']),'qualityNote')
  +field('scale','scale',opt.scale,[25,50,75,100,150,200].map(v=>[v,v+'%']),'scaleNote')
  +field('height','height',opt.height,[0,360,480,720,1080,1440,2160].map(v=>[v,v?v+'p':tr('original')]))
  +field('bitrate','bitrate',opt.bitrate,[64,96,128,160,192,256,320].map(v=>[v,v+' '+tr('kbps')]),'bitNote')
  +actions('editApply','apply'));
 editing=row;
 if(row)modal.querySelector('[name=target]').onchange=e=>modal.querySelector('.description').textContent=hint(row.ext,e.target.value)||label(row.ext)+' · '+bytes(row.size);
}
function editApply(){
 const r=editing, {target,...values}=readForm();
 if(!r){Object.assign(config,values);save()}
 for(const f of r?[r]:ready()){
   if(f.status==='active'||!queue.includes(f))continue;
   f.options={...values};
   if(target)updateTarget(f,target)
 }
 if(target)eventFX('format');
 dismiss();render();toast(tr('saved'))
}
function detail(r){
 let message=r.status==='error'?notice(r.error):r.status==='active'?tr('processing'):notice(r.note)||hint(r.ext,r.target);
 dialog(r.name,`<p class="description">${esc(label(r.ext))} → ${esc(label(r.target))} · ${bytes(r.size)}</p>
 <p class="detailText ${r.status==='error'?'danger':''}">${esc(message)}</p><div class="actions">${soft('','dismiss','close')}${r.status==='error'?`<button class="solid" data-act="fix">${tr('item')}</button>`:''}</div>`);
 editing=r
}
function outputFolder(){
 if(running)return;
 if(!folder){post('folder');return}
 dialog(tr('folder'),`<p class="description">${esc(folder)}</p><div class="actions">${soft('','reset','beside')}${soft('folder','browse','folder')}</div>`)
}
function confirmClear(log){
 if(!log&&running)return;
 dialog(tr(log?'clearHistory':'clear')+'?',`<p class="description">${tr('noDelete')}</p>`+actions(log?'discardHistory':'discard','yes'))
}
