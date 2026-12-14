import {spawn} from "node:child_process";
import {mkdtemp,rm,writeFile} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {setTimeout as sleep} from "node:timers/promises";
import {StringDecoder} from "node:string_decoder";
import {createServer} from "node:http";

const limit=1024*1024;
const checkReady=origin=>`location.origin===${JSON.stringify(origin)}&&Boolean(document.body?.innerText.includes("我的应用"))`;

function client(send){
  let next=1;
  let closed=false;
  const waiting=new Map();
  function close(){
    closed=true;
    for(const {reject,timer} of waiting.values()){
      clearTimeout(timer);
      reject(Error("browser transport closed"));
    }
    waiting.clear();
  }
  return {
    close,
    receive(raw){
      if(typeof raw!=="string"||raw.length>limit){close();return;}
      let data;
      try{data=JSON.parse(raw);}catch{close();return;}
      const entry=waiting.get(data.id);
      if(!entry)return;
      clearTimeout(entry.timer);
      waiting.delete(data.id);
      if(data.error||data.type==="error")entry.reject(Error("browser protocol refused a command"));
      else entry.resolve(data.result);
    },
    call(method,params={},sessionId,timeout=5000){
      if(closed)return Promise.reject(Error("browser transport closed"));
      const id=next++;
      return new Promise((resolve,reject)=>{
        const timer=setTimeout(()=>{
          waiting.delete(id);
          reject(Error("browser operation timed out"));
        },timeout);
        waiting.set(id,{resolve,reject,timer});
        try{send(JSON.stringify({id,method,params,...(sessionId?{sessionId}:{})}));}
        catch{clearTimeout(timer);waiting.delete(id);reject(Error("browser pipe unavailable"));}
      });
    },
  };
}

function chromiumPipe(child){
  const input=child.stdio[3],output=child.stdio[4];
  const rpc=client(msg=>input.write(msg+"\0"));
  const decoder=new StringDecoder("utf8");
  let fragment="";
  output.on("data",chunk=>{
    fragment+=decoder.write(chunk);
    let i;
    while((i=fragment.indexOf("\0"))!==-1){
      rpc.receive(fragment.slice(0,i));
      fragment=fragment.slice(i+1);
    }
    if(fragment.length>limit)rpc.close();
  });
  for(const event of ["close","error"])output.on(event,rpc.close);
  input.on("error",rpc.close);
  child.on("error",rpc.close);
  child.on("exit",rpc.close);
  return rpc;
}

async function waitForSchool(alive,check,timeout){
  const deadline=Date.now()+timeout;
  while(Date.now()<deadline&&alive()){
    let ready;
    try{ready=await check();}catch{} // Navigation can briefly destroy the document.
    if(ready)return;
    await sleep(500);
  }
  throw Error("登录窗口已关闭或等待超时");
}

async function temporaryProfile(task,base=tmpdir()){
  const profile=await mkdtemp(join(base,"neu-jw-browser-"));
  try{return await task(profile);}
  finally{await rm(profile,{recursive:true,force:true,maxRetries:6,retryDelay:120}).catch(()=>{});}
}

async function ownedBrowser(path,args,stdio,task){
  const child=spawn(path,args,{stdio,windowsHide:false});
  let exited=false;
  const exit=new Promise(resolve=>{
    const done=()=>{exited=true;resolve();};
    child.once("error",done);
    child.once("exit",done);
  });
  try{return await task(child,()=>!exited);}
  finally{
    if(!exited)child.kill();
    await Promise.race([exit,sleep(2200,undefined,{ref:false})]);
  }
}

export async function chromiumSession(path,initial,origin,urls,{headless=false}={}){
  return temporaryProfile(profile=>ownedBrowser(path,[
    "--remote-debugging-pipe",`--user-data-dir=${profile}`,"--no-first-run","--no-default-browser-check",
    "--disable-sync",...(headless?["--headless=new"]:[]),"about:blank",
  ],["ignore","ignore","ignore","pipe","pipe"],async (child,alive)=>{
    const rpc=chromiumPipe(child);
    try{
      const {targetInfos}=await rpc.call("Target.getTargets",{},undefined,18000);
      const target=targetInfos.find(t=>t.type==="page");
      const targetId=target?.targetId??(await rpc.call("Target.createTarget",{url:"about:blank"})).targetId;
      const {sessionId}=await rpc.call("Target.attachToTarget",{targetId,flatten:true});
      await rpc.call("Page.navigate",{url:initial},sessionId);
      await waitForSchool(alive,async()=>{
        const {result}=await rpc.call("Runtime.evaluate",{expression:checkReady(origin),returnByValue:true},sessionId);
        return result?.value===true;
      },headless?12000:300000);
      const {cookies}=await rpc.call("Network.getCookies",{urls},sessionId);
      return cookies.filter(c=>!c.partitionKey);
    }finally{
      await rpc.call("Browser.close",{},undefined,1000).catch(()=>{});
      rpc.close();
    }
  }));
}

function bidiAddress(child){
  return new Promise((resolve,reject)=>{
    let buffer="";
    function clean(){
      clearTimeout(timer);
      child.stderr.off("data",onData);
      child.stderr.resume();
      child.off("exit",failed);
      child.off("error",failed);
    }
    function failed(){clean();reject(Error("Firefox 未启动专用窗口"));}
    const timer=setTimeout(failed,18000);
    function onData(part){
      buffer=(buffer+part.toString()).slice(-65536);
      const port=/WebDriver BiDi listening on ws:\/\/127\.0\.0\.1:(\d{1,5})(?:\/session)?(?:\s|$)/u.exec(buffer)?.[1];
      if(port&&Number(port)>0&&Number(port)<=65535){
        clean();
        resolve(`ws://127.0.0.1:${port}/session`);
      }
    }
    child.stderr.on("data",onData);
    child.once("exit",failed);
    child.once("error",failed);
  });
}

async function bidiClient(url){
  const socket=new WebSocket(url);
  const rpc=client(msg=>socket.send(msg));
  socket.addEventListener("message",e=>rpc.receive(e.data));
  socket.addEventListener("close",rpc.close);
  socket.addEventListener("error",rpc.close);
  await new Promise((resolve,reject)=>{
    const timer=setTimeout(fail,6000);
    function done(){clearTimeout(timer);resolve();}
    function fail(){clearTimeout(timer);socket.close();reject(Error("Firefox 本机连接未就绪"));}
    socket.addEventListener("open",done,{once:true});
    socket.addEventListener("error",fail,{once:true});
  });
  return {rpc,close(){rpc.close();socket.close();}};
}

export async function firefoxSession(path,initial,origin,{headless=false,profileBase}={}){
  // Snap/Flatpak may not see a host /tmp. Keep the private profile beneath
  // the supplied per-user state directory when the caller selects one.
  const base=profileBase;
  return temporaryProfile(async profile=>{
    await writeFile(join(profile,"user.js"),'user_pref("browser.shell.checkDefaultBrowser", false);\n');
    return ownedBrowser(path,["--no-remote","--profile",profile,"--remote-debugging-port","0",
      ...(headless?["--headless"]:[]),"about:blank"],["ignore","ignore","pipe"],async(child,alive)=>{
      const session=await bidiClient(await bidiAddress(child));
      const {rpc}=session;
      try{
        await rpc.call("session.new",{capabilities:{alwaysMatch:{}}});
        const {contexts}=await rpc.call("browsingContext.getTree",{maxDepth:0});
        const context=contexts[0]?.context??(await rpc.call("browsingContext.create",{type:"tab"})).context;
        await rpc.call("browsingContext.navigate",{context,url:initial,wait:"none"});
        await waitForSchool(alive,async()=>{
          const result=await rpc.call("script.evaluate",{expression:checkReady(origin),target:{context},awaitPromise:false});
          return result.type==="success"&&result.result?.value===true;
        },headless?12000:300000);
        const host=new URL(origin).hostname;
        const partition={type:"context",context};
        const hostOnly=await rpc.call("storage.getCookies",{filter:{domain:host},partition});
        const dotted=await rpc.call("storage.getCookies",{filter:{domain:"."+host},partition});
        return [...hostOnly.cookies,...dotted.cookies].map(c=>({
          name:c.name,domain:c.domain,path:c.path,expires:c.expiry??-1,
          value:c.value?.type==="string"?c.value.value:
            c.value?.type==="base64"?Buffer.from(c.value.value,"base64").toString("utf8"):null,
        }));
      }finally{
        await rpc.call("browser.close",{},undefined,1000).catch(()=>{});
        session.close();
      }
    });
  },base);
}


// A synthetic page with an HttpOnly cookie verifies navigation and session
// extraction through the real browser. It never visits or logs into NEU.
export async function browserProtocolSmoke(path,family){
  const server=createServer((_req,res)=>{
    res.writeHead(200,{"Content-Type":"text/html; charset=utf-8",
      "Set-Cookie":"NEU_SMOKE=synthetic; Path=/; HttpOnly; SameSite=Strict"});
    res.end("<!doctype html><title>Smoke</title><main>我的应用</main>");
  });
  try{
    await new Promise((resolve,reject)=>{
      server.once("error",reject);
      server.listen(0,"127.0.0.1",resolve);
    });
    const origin=`http://127.0.0.1:${server.address().port}`;
    const cookies=family==="chromium"
      ?await chromiumSession(path,origin+"/",origin,[origin+"/"],{headless:true})
      :await firefoxSession(path,origin+"/",origin,{headless:true});
    if(!cookies.some(c=>c.name==="NEU_SMOKE"&&c.value==="synthetic"))throw Error("synthetic Cookie was not transferred");
  }finally{
    server.close();
    server.closeAllConnections();
  }
}
