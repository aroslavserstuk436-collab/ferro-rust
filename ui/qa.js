// Only embedded in builds made with --features qa.
const checkResults = [];
let qaStarted = false;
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
    post('qa',{checkResults,lang:config.lang,history:historyRows.length,nativeDrag});
   },350)
 }
});
setTimeout(()=>post('qa',{timeout:true,result:qaLog()}),60000);
