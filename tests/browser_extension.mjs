import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {test} from "node:test";
import {runInNewContext} from "node:vm";

const root=new URL("../browser-extension/",import.meta.url);
const code=await readFile(new URL("popup.js",root),"utf8");
const manifest=JSON.parse(await readFile(new URL("manifest.json",root),"utf8"));
const secret="a".repeat(64);
const fixtures=[
  {name:"OK",value:"demo",domain:".jwxt.neu.edu.cn",path:"/jwapp"},
  {name:"BAD",value:"discard",domain:"neu.edu.cn",path:"/"},
  {name:"PRIVATE",value:"discard",domain:"jwxt.neu.edu.cn",path:"/",partitionKey:{}},
  {name:"OTHER",value:"discard",domain:"example.org",path:"/"},
];
function popup(url){
  const status={textContent:""};
  let click;
  let read=0;
  const sent=[];
  const button={disabled:false,addEventListener:(_,callback)=>{click=callback;}};
  runInNewContext(code,{
    URL,AbortSignal,
    document:{getElementById:name=>name==="sync"?button:status},
    chrome:{
      tabs:{query:async()=>[{url,cookieStoreId:"example-container"}]},
      cookies:{getAll:async ({domain,storeId})=>{
        assert.equal(domain,"jwxt.neu.edu.cn");
        assert.equal(storeId,"example-container");
        read++;
        return fixtures;
      }},
    },
    fetch:async (url,init)=>{sent.push({url,init});return {ok:true};},
  });
  return {status,click,sent,reads:()=>read};
}

test("requests only explicit school and loopback hosts",()=>{
  assert.deepEqual(manifest.permissions,["activeTab","cookies"]);
  assert.deepEqual(manifest.host_permissions,["https://jwxt.neu.edu.cn/*","http://127.0.0.1/*"]);
});

test("never reads cookies on an arbitrary or unarmed tab",async ()=>{
  for(const url of ["https://example.org/#neu-jw="+secret,"http://127.0.0.1:7351/"]){
    const result=popup(url);
    await result.click();
    assert.equal(result.reads(),0);
    assert.deepEqual(result.sent,[]);
  }
});

test("sends only the exact school session to the armed loopback port",async ()=>{
  const result=popup("http://127.0.0.1:7351/#neu-jw="+secret);
  await result.click();
  assert.equal(result.reads(),1);
  assert.equal(result.sent.length,1);
  const [{url,init}]=result.sent;
  assert.equal(url,"http://127.0.0.1:7351/session");
  assert.equal(init.headers.Authorization,"Bearer "+secret);
  assert.equal(init.redirect,"error");
  assert.deepEqual(JSON.parse(init.body),{
    cookies:[{name:"OK",value:"demo",domain:".jwxt.neu.edu.cn",path:"/jwapp",expires:-1}],
  });
});
