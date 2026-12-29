// Only embedded in builds made with --features qa.
const checkResults = [];
let qaStarted = false;
function testUpdates(){
 const original=updateInfo,lang=config.lang;
 try{
  for(const code of ['en','uk']){
   config.lang=code;settings();
   const button=modal.querySelector('[data-act=checkUpdate]');
   const toggle=modal.querySelector('[name=autoUpdates]');
   if(!appVersion||!$('.updates b').textContent.includes(appVersion))throw Error('Missing current version');
   if(toggle.checked!==config.autoUpdates)throw Error('Update toggle out of sync');
   toggle.click();
   if(readForm().autoUpdates===config.autoUpdates)throw Error('Update toggle not editable');
   for(const state of ['checking','downloading','ready','latest','offline','auth','blocked','failed','disabled','installed']){
    receiveUpdate({state,version:'3.9.1',percent:47});
    const status=$('.updates [role=status]').textContent;
    if(!status||status.includes('update_'))throw Error('Missing translation for '+state);
    if(button.disabled!==['checking','downloading','ready'].includes(state))throw Error('Invalid button state '+state);
    if(state==='downloading'&&(!status.includes('47%')||$('.updates progress').value!==47))throw Error('Progress missing');
    if($('.dbody').scrollWidth>$('.dbody').clientWidth+3)throw Error('Settings overflow '+state);
   }
  }
 }catch(err){qaErrors.push(String(err))}
 finally{dismiss();config.lang=lang;updateInfo=original}
}
host.addEventListener('message',({data:m})=>{
 if (m.type==='add'&&!qaStarted) {
   qaStarted=true;
   setTimeout(()=>post('capture'),900);
   setTimeout(()=>{
    checkResults.push(qaLog());
    runTest(2,'basic');
    checkResults.push(qaLog());
    runTest(3,'basic');
   },1550)
 }
 if(m.type==='result'&&!running){
   setTimeout(()=>{
    checkResults.push(qaLog());
    for(const n of [4,5,6,7,8]){runTest(n,'basic'); checkResults.push(qaLog())}
    testUpdates();checkResults.push(qaLog());
    post('qa',{checkResults,lang:config.lang,history:historyRows.length,nativeDrag});
   },350)
 }
});
setTimeout(()=>post('qa',{timeout:true,result:qaLog()}),60000);
