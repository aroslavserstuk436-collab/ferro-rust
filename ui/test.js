const qaErrors=[];
window.addEventListener('error',e=>qaErrors.push(e.message+' at '+e.lineno));
window.addEventListener('unhandledrejection',e=>qaErrors.push(String(e.reason)));
const click=s=>{let b=$(s);if(!b)throw Error('Missing '+s);b.click()};
window.runTest=(n,suite)=>{
 try{
   if(suite==='visual'){
    if(n===1){fluid.pointer(.36,.26);fluid.set({hover:true})}
    if(n===2){fluid.set({hover:false,mode:'ultra'});drag(true)}
   }else if(suite==='basic'){
    if(n===1){fluid.pointer(.445,.41);fluid.set({hover:true})}
    if(n===2){fluid.set({hover:false});click('#to')}
    if(n===3){dismiss();start()}
    if(n===4)go('queue');
    if(n===5)go('history');
    if(n===6){go('convert');settings()}
    if(n===7){dismiss();config.lang='uk';localize();render();drag(true)}
    if(n===8){drag(false);config.mode='ultra';setMotion()}
   }else{
    if(n===0){editor(queue[0]);modal.querySelector('[name=target]').value='webm';modal.querySelector('[name=quality]').value='75';editApply()}
    if(n===1){start();setTimeout(stopRun,130)}
    if(n===2){go('queue');editor()}
    if(n===3){dismiss();removeRow(queue[1])}
    if(n===4){queue=[];go('convert');config.mode='minimal';setMotion()}
    if(n===5){config.mode='ultra';setMotion();config.lang='uk';localize();render()}
    if(n===6){click('#from');document.querySelector('#lookup').value='mp4';$('#lookup').dispatchEvent(new Event('input'));click('[data-choice=mp4]');click('#to');click('[data-choice=mp3]');editor();modal.querySelector('[name=quality]').value='85';editApply()}
    if(n===7)start();
    if(n===8){config.reduced=true;setMotion();go('queue')}
    if(n===9)go('convert');
    if(n===10)start();
    if(n===11){go('queue')}
    if(n===12){go('convert');config.reduced=false;setMotion();fluid.set({hidden:true})}
    if(n===13){fluid.set({hidden:false});settings()}
   }
 }catch(err){qaErrors.push(String(err))}
};
window.qaLog=()=>({errors:qaErrors,webgl:fluid.stats,queue:queue.map(r=>[r.name,r.target,r.status,r.progress,r.options.quality,r.error||'']),page,modal:modal.open,view:[innerWidth,innerHeight],overflow:$$('.item,.listHead,.dbody').filter(el=>el.scrollWidth>el.clientWidth+3).map(el=>el.className)});
