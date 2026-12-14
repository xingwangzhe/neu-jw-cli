// This app owns its isolated sign-in context. Never attach to the user's browser.
import { chromium, request } from "playwright-core";
import { mkdir, lstat, rename, unlink, readFile, writeFile, open } from "node:fs/promises";
import { homedir } from "node:os";
import { join, isAbsolute } from "node:path";
import { spawnSync } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";

const windows = process.platform === "win32";
if (!windows) process.umask(0o077);
const root = process.env.XDG_STATE_HOME || (windows
  ? (process.env.LOCALAPPDATA || join(homedir(), "AppData", "Local"))
  : join(homedir(), ".local/state"));
const dir = join(root, "neu-jw");
const file = join(dir, windows ? "login.dpapi" : "login.json");
const site = "https://jwxt.neu.edu.cn";
const portal = site + "/jwapp/sys/homeapp/home/index.html?av=&contextPath=/jwapp#/";
const probe = {path:"/jwapp/sys/pyfagl/modules/pyfacxcd/pyfacdxxcx.do", method:"POST",
  params:[["querySetting","[]"],["pageSize","10"],["pageNumber","1"]]};
const fail = message => {throw new UserError(message)};
class UserError extends Error {}

async function check(path, directory) {
  const s = await lstat(path);
  const badType = directory ? !s.isDirectory() : !s.isFile();
  if (badType || (!windows && (s.uid !== process.getuid() ||
      (s.mode & 0o777) !== (directory ? 0o700 : 0o600))))
    fail("登录状态目录须为本人所有的 0700 目录，文件须为 0600 普通文件");
}
// Windows does not give Node/Bun POSIX file-mode semantics; bind stored
// session state to the OS user with DPAPI. Pass bytes via stdin only.
function dpapi(input, seal) {
  const systemRoot = process.env.SystemRoot;
  if (!systemRoot || !isAbsolute(systemRoot)) fail("无法定位 Windows DPAPI 宿主");
  const action = seal ? "Protect" : "Unprotect";
  const source = "$ErrorActionPreference='Stop'; Add-Type -AssemblyName System.Security; " +
    "$b=[Convert]::FromBase64String([Console]::In.ReadToEnd()); " +
    `$r=[System.Security.Cryptography.ProtectedData]::${action}($b,$null,[System.Security.Cryptography.DataProtectionScope]::CurrentUser); ` +
    "[Console]::Write([Convert]::ToBase64String($r));";
  const exe = join(systemRoot, "System32", "WindowsPowerShell", "v1.0", "powershell.exe");
  const result = spawnSync(exe, ["-NoLogo","-NoProfile","-NonInteractive","-Command",source], {
    input:input.toString("base64"),encoding:"utf8",windowsHide:true,timeout:15000,maxBuffer:4*1024*1024,
  });
  if (result.status !== 0 || !result.stdout?.trim()) fail("Windows DPAPI 无法处理登录状态，请重新登录");
  return Buffer.from(result.stdout.trim(),"base64");
}
async function query(api, {path,method,params}) {
  const dictionaryMethod = new Map([
    ["/jwapp/code/83a986fc-e677-400e-99a4-c7bb39c2ca35.do", "POST"],
    ["/jwapp/code/f16d9776-48f4-44a5-a536-e569f574b5d4.do", "POST"],
    ["/jwapp/code/97dee530-5ccd-4e37-ad15-e2ee05f7cd0a.do", "GET"],
  ]).get(path);
  const modulePath = /^\/jwapp\/sys\/[a-zA-Z0-9_/]+\.do$/.test(path);
  if (!(modulePath && ["GET","POST"].includes(method)) && !(dictionaryMethod === method && dictionaryMethod && params.length === 0))
    fail("查询参数错误");
  const values=Object.fromEntries(params);
  const response=await api.fetch(site+path, {
    method, timeout:25000, maxRedirects:0,
    headers:dictionaryMethod
      ? {Accept:"application/json, text/javascript, */*; q=0.01",
         "Content-Type":"application/x-www-form-urlencoded; charset=UTF-8",
         Referer:site+"/jwapp/sys/kxjas/*default/index.do","X-Requested-With":"XMLHttpRequest"}
      : {Accept:"application/json","X-Requested-With":"XMLHttpRequest","Fetch-Api":"true"},
    ...(method==="POST"?{form:values}:{params:values})
  });
  const status=response.status();
  if ((status>=300&&status<400)||status===401||response.headers()["content-type"]?.includes("text/html"))
    fail("需要重新登录，请运行 neu-jw login");
  if (status!==200) fail("学校返回 HTTP "+status);
  if ((await response.body()).length>33554432) fail("响应超过 32 MiB");
  const data=await response.json();
  if(data?.code==="401") fail("登录已失效，请运行 neu-jw login");
  if(data?.code==="403") fail("当前身份没有该查询权限");
  if(data?.code!=="0"||data.datas==null) fail("教务响应不符合预期，未确认登录状态");
  return data;
}

const attachmentLimit = 32 * 1024 * 1024;
const maxAttachmentCount = 64;
const safeId = /^[A-Za-z0-9_-]{1,160}$/u;
const digest = bytes => createHash("sha256").update(bytes).digest("hex");

async function readStdinJson() {
  let size=0;
  const chunks=[];
  for await (const chunk of process.stdin) {
    size+=chunk.length;
    if (size>1024*1024) fail("查询参数超过 1 MiB");
    chunks.push(chunk);
  }
  return JSON.parse(Buffer.concat(chunks).toString("utf8"));
}

async function privateDirectory(path) {
  await mkdir(path,{mode:0o700}).catch(e=>{if(e.code!=="EEXIST") throw e});
  await check(path,true);
}

async function atomicFile(dir,name,data) {
  const tmp=join(dir,randomUUID());
  try {
    await writeFile(tmp,data,{mode:0o600,flag:"wx"});
    await rename(tmp,join(dir,name));
  } finally {await unlink(tmp).catch(()=>{});}
}

function downloadPath(item) {
  if (typeof item.id!=="string"||!safeId.test(item.id)||typeof item.fileUrl!=="string") return null;
  let url;
  try { url=new URL(item.fileUrl,site); } catch { return null; }
  // The manifest's download token and its stable attachment ID may differ.
  const route=/^\/jwapp\/sys\/emapcomponent\/file\/getAttachmentFile\/[A-Za-z0-9_-]{1,160}\.do$/u;
  if (url.origin!==site || url.username || url.password || url.hash
      || !route.test(url.pathname)
      || (url.search!=="" && url.search!=="?callerApp=xxzxapp")) return null;
  return url;
}

function cookieHeader(state,path) {
  return state.cookies
    .filter(c=>c.domain.replace(/^\./u,"")==="jwxt.neu.edu.cn"
      && (c.expires===-1||c.expires>Date.now()/1000)
      && (path===c.path||path.startsWith(c.path.endsWith("/")?c.path:c.path+"/")))
    .sort((a,b)=>b.path.length-a.path.length)
    .map(c=>c.name+"="+c.value)
    .join("; ");
}

async function cachedAttachment(item,url,state) {
  const size=Number(item.size);
  if (!Number.isSafeInteger(size)||size<0||size>attachmentLimit)
    return {status:"skipped-size",max_bytes:attachmentLimit};
  const cache=join(dir,"message-attachments");
  await privateDirectory(cache);
  const objects=join(cache,"objects"), index=join(cache,"index");
  await privateDirectory(objects);
  await privateDirectory(index);
  const ext=(item.name?.match(/\.([a-z0-9]{1,8})$/iu)?.[1]??"bin").toLowerCase();
  const suffix=new Set(["pdf","doc","docx","xlsx","xls","ppt","pptx","txt","csv","zip","rar","7z","jpg","jpeg","png","webp","gif","odt","ods","odp","mp4","mp3","wav"]).has(ext)?ext:"bin";
  const cacheKey=digest(JSON.stringify([item.id,item.ts??null,size,suffix]));
  const indexPath=join(index,cacheKey+".json");
  let previous;
  try {
    await check(indexPath,false);
    if((await lstat(indexPath)).size<=4096) previous=JSON.parse(await readFile(indexPath,"utf8"));
  } catch(e) {
    if(e.code!=="ENOENT"&&!(e instanceof SyntaxError)) throw e;
  }
  if (typeof previous?.sha256==="string" && /^[a-f0-9]{64}$/u.test(previous.sha256)) {
    const path=join(objects,previous.sha256+"."+suffix);
    try {
      await check(path,false);
      if((await lstat(path)).size===size && digest(await readFile(path))===previous.sha256)
        return {status:"cached",path,sha256:previous.sha256,size,content_type:previous.content_type??null};
    } catch(e) {if(e.code!=="ENOENT")throw e;}
  }
  const response=await fetch(url,{redirect:"error",signal:AbortSignal.timeout(30000),
    headers:{Cookie:cookieHeader(state,url.pathname),Referer:site+"/jwapp/sys/xxzxapp/*default/index.do"}});
  const contentType=response.headers.get("content-type")??"";
  const declared=response.headers.get("content-length");
  if(!response.ok||!response.body||/^text\/html|application\/json/i.test(contentType)){
    if(response.body)await response.body.cancel().catch(()=>{});
    fail("附件下载未返回文件");
  }
  if(declared!==null && Number(declared)>attachmentLimit) {
    await response.body.cancel().catch(()=>{});
    return {status:"skipped-size",max_bytes:attachmentLimit};
  }
  const tmp=join(objects,randomUUID()), hash=createHash("sha256");
  let received=0;
  try {
    const handle=await open(tmp,"wx",0o600);
    try{
      for await(const part of response.body){
        received+=part.length;
        if(received>attachmentLimit||received>size)fail("附件大小与教务清单不符");
        hash.update(part);
        await handle.writeFile(part);
      }
    }finally{await handle.close();}
    if(received!==size)fail("附件大小与教务清单不符");
    const sha256=hash.digest("hex");
    const path=join(objects,sha256+"."+suffix);
    await rename(tmp,path);
    await atomicFile(index,cacheKey+".json",JSON.stringify({sha256,content_type:contentType}));
    return {status:"downloaded",path,sha256,size,content_type:contentType};
  }finally{await unlink(tmp).catch(()=>{});}
}

async function messageAttachments(api,state,{token,download}) {
  if(typeof token!=="string"||!safeId.test(token)||typeof download!=="boolean") fail("无效的附件标记");
  const res=await api.post(site+"/jwapp/sys/emapcomponent/file/getUploadedAttachment.do",{
    form:{fileToken:token},maxRedirects:0,timeout:15000,headers:{"X-Requested-With":"XMLHttpRequest"}});
  if(res.status()!==200||(await res.body()).length>1024*1024)fail("附件清单读取失败");
  const value=await res.json();
  if(value?.success!==true||!Array.isArray(value.items)||value.items.length>maxAttachmentCount)
    fail("附件清单格式不正确");
  const items=[];
  for(const item of value.items){
    const url=downloadPath(item);
    const meta={name:item.name,size:Number(item.size),updated_at:item.ts??null};
    if (!url) items.push({...meta,status:"unsupported-file-url"});
    else if (!download) items.push({...meta,status:"listed"});
    else {
      try{items.push({...meta,...await cachedAttachment(item,url,state)});}
      catch(e){items.push({...meta,status:"download-failed",error:e instanceof UserError?e.message:"附件下载或缓存失败"});}
    }
  }
  return {items};
}

async function signIn(){
  const browser=await chromium.launch({channel:"chrome",headless:false,timeout:20000});
  try {
    const context=await browser.newContext();
    const page=await context.newPage();
    console.error("请在专用窗口自行完成学校登录，看到终端成功提示前请勿关窗。");
    await page.goto(portal,{waitUntil:"commit",timeout:30000});
    await page.getByText("我的应用",{exact:true}).first().waitFor({state:"visible",timeout:300000});
    if(new URL(page.url()).origin!==site) fail("未返回学校教务门户");
    await query(context.request,probe);
    // Retain only the school application's state, never the identity provider's.
    const state=await context.request.storageState();
    state.cookies=state.cookies.filter(c=>c.domain.replace(/^\./,"")==="jwxt.neu.edu.cn");
    state.origins=[];
    const independent=await request.newContext({storageState:state});
    try {await query(independent,probe)} finally {await independent.dispose()}
    const tmp=join(dir,randomUUID());
    try {
      const bytes=Buffer.from(JSON.stringify(state));
      await writeFile(tmp,windows?dpapi(bytes,true):bytes,{mode:0o600,flag:"wx"});
      await rename(tmp,file);
    } finally {await unlink(tmp).catch(()=>{})}
    console.log("已验证独立查询并保存教务登录态。");
  } finally {await browser.close()}
}

async function main(){
  if(!isAbsolute(root)) fail("XDG_STATE_HOME 必须是绝对路径");
  const mode=process.argv[2];
  if(mode==="runtime-self-test"){
    if(windows){
      const probe=Buffer.from("neu-jw-runtime-smoke");
      const sealed=dpapi(probe,true);
      if(sealed.equals(probe)||!dpapi(sealed,false).equals(probe)) fail("DPAPI 自检失败");
    }
    return;
  }
  if(mode==="login") await mkdir(dir,{recursive:true,mode:0o700});
  await check(dir,true);
  if(mode==="login") return signIn();
  await check(file,false);
  if(mode==="logout"){
    await unlink(file);
    console.log("已移除 CLI 本地登录态，未注销其他浏览器。");
    return;
  }
  const bytes=await readFile(file);
  const state=JSON.parse((windows?dpapi(bytes,false):bytes).toString("utf8"));
  const api=await request.newContext({storageState:state});
  try {
    if(mode==="status"){
      await query(api,probe);
      console.log("教务登录态有效，已验证培养方案列表查询。");
    } else if(mode==="request"){
      const data=await query(api,await readStdinJson());
      process.stdout.write(JSON.stringify(data));
    } else if(mode==="message-attachments"){
      const data=await messageAttachments(api,state,await readStdinJson());
      process.stdout.write(JSON.stringify(data));
    } else fail("未知操作");
  } finally {await api.dispose()}
}
main().catch(e=>{
  console.error(e instanceof UserError?e.message:e.code==="ENOENT"?"没有本地登录态，请先运行 neu-jw login":
    e.name==="TimeoutError"?"登录或查询超时":"操作失败，请检查 Chrome、网络和学校登录状态");
  process.exitCode=1;
});
