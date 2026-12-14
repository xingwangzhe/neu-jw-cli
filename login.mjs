// This app owns its isolated sign-in context. Never attach to the user's browser.
import { mkdir, lstat, rename, unlink, readFile, writeFile, open, access, stat, mkdtemp, rm } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import { join, isAbsolute, basename, delimiter } from "node:path";
import { spawn, spawnSync } from "node:child_process";
import { createHash, randomBytes, randomUUID, timingSafeEqual } from "node:crypto";
import { createServer } from "node:http";
import { constants as fsConstants } from "node:fs";
import { setTimeout as sleep } from "node:timers/promises";

const windows = process.platform === "win32";
if (!windows) process.umask(0o077);
const root = process.env.XDG_STATE_HOME || (windows
  ? (process.env.LOCALAPPDATA || join(homedir(), "AppData", "Local"))
  : join(homedir(), ".local/state"));
const dir = join(root, "neu-jw");
const file = join(dir, windows ? "login.dpapi" : "login.json");
const site = "https://jwxt.neu.edu.cn";
const portal = site + "/jwapp/sys/homeapp/home/index.html";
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
const dictionaryMethods = new Map([
    ["/jwapp/code/83a986fc-e677-400e-99a4-c7bb39c2ca35.do", "POST"],
    ["/jwapp/code/f16d9776-48f4-44a5-a536-e569f574b5d4.do", "POST"],
    ["/jwapp/code/97dee530-5ccd-4e37-ad15-e2ee05f7cd0a.do", "GET"],
]);
const maxQueryBytes = 1024 * 1024;
const maxResponseBytes = 32 * 1024 * 1024;

// Native Fetch supplies the per-process connection pool. Only requests to the
// exact HTTPS origin can receive the session, including after a Set-Cookie.
async function queryBytes(state, {path,method,params}, fetchRequest=fetch) {
  const dictionaryMethod = dictionaryMethods.get(path);
  const modulePath = typeof path==="string" && /^\/jwapp\/sys\/[a-zA-Z0-9_/]+\.do$/.test(path);
  if (!(modulePath && ["GET","POST"].includes(method)) && !(dictionaryMethod === method && dictionaryMethod && params.length === 0))
    fail("查询参数错误");
  const url=new URL(path,site);
  const fields=new URLSearchParams(params);
  const headers=dictionaryMethod
      ? {Accept:"application/json, text/javascript, */*; q=0.01",
         "Content-Type":"application/x-www-form-urlencoded; charset=UTF-8",
         Referer:site+"/jwapp/sys/kxjas/*default/index.do","X-Requested-With":"XMLHttpRequest"}
      : {Accept:"application/json","X-Requested-With":"XMLHttpRequest","Fetch-Api":"true"};
  const cookie=cookieHeader(state,url.pathname);
  if(cookie) headers.Cookie=cookie;
  if(method==="GET") url.search=fields.toString();
  const response=await fetchRequest(url,{
    method,headers,redirect:"manual",signal:AbortSignal.timeout(25000),
    ...(method==="POST"?{body:fields}:{})
  });
  const status=response.status;
  if ((status>=300&&status<400)||status===401||response.headers.get("content-type")?.includes("text/html")){
    await response.body?.cancel();
    fail("需要重新同步登录态，请运行 neu-jw login");
  }
  if(status!==200||!response.body) {
    await response.body?.cancel();
    fail("学校返回 HTTP "+status);
  }
  if(Number(response.headers.get("content-length"))>maxResponseBytes){
    await response.body.cancel();
    fail("响应超过 32 MiB");
  }
  updateCookies(state,url.pathname,response.headers.getSetCookie());
  return boundedBytes(response.body,maxResponseBytes,"响应超过 32 MiB");
}

async function boundedBytes(stream,limit,error){
  let size=0;
  const chunks=[];
  for await(const chunk of stream){
    size+=chunk.length;
    if(size>limit)fail(error);
    chunks.push(chunk);
  }
  return Buffer.concat(chunks,size);
}

const domain="jwxt.neu.edu.cn";
const cookieName=/^[!#$%&'*+.^_`|~0-9A-Za-z-]{1,256}$/u;
function sanitizeCookies(cookies){
  if(!Array.isArray(cookies))fail("没有收到教务 Cookie 列表");
  return cookies.filter(c=>c&&typeof c.domain==="string"&&c.domain.replace(/^\./u,"")===domain
    &&typeof c.name==="string"&&cookieName.test(c.name)
    &&typeof c.value==="string"&&/^[\x21-\x3a\x3c-\x7e]{0,4096}$/u.test(c.value)
    &&typeof c.path==="string"&&c.path.startsWith("/")&&c.path.length<=1024
    &&(c.expires===-1||Number.isFinite(c.expires)))
    .map(c=>({domain,name:c.name,value:c.value,path:c.path,expires:c.expires}));
}
function updateCookies(state,path,setCookies){
  for(const row of setCookies){
    const [pair,...pieces]=row.split(";");
    const i=pair.indexOf("=");
    if(i<=0)continue;
    const attrs=new Map(pieces.map(a=>a.trim().split(/=(.*)/su,2)).map(([k,v])=>[k.toLowerCase(),v]));
    const chosenPath=attrs.get("path");
    const maxAge=attrs.get("max-age");
    const expires=attrs.get("expires");
    const date=expires?Date.parse(expires):NaN;
    const cookie={
      name:pair.slice(0,i).trim(),value:pair.slice(i+1).trim(),domain:(attrs.get("domain")||domain).toLowerCase(),
      path:chosenPath?.startsWith("/")?chosenPath:(path.slice(0,path.lastIndexOf("/"))||"/"),
      expires:maxAge&&/^-?\d{1,10}$/u.test(maxAge)
        ? Math.floor(Date.now()/1000)+Number(maxAge)
        : Number.isFinite(date)?Math.floor(date/1000):-1,
    };
    const [accepted]=sanitizeCookies([cookie]);
    if(!accepted)continue;
    state.cookies=state.cookies.filter(c=>c.name!==accepted.name||c.path!==accepted.path);
    if(accepted.expires===-1||accepted.expires>Date.now()/1000)state.cookies.push(accepted);
  }
}
async function query(api, spec) {
  let data;
  try { data=JSON.parse(await queryBytes(api,spec)); }
  catch(e) {
    if(e instanceof SyntaxError) fail("教务响应不是 JSON");
    throw e;
  }
  if(data?.code==="401") fail("登录已失效，请运行 neu-jw login");
  if(data?.code==="403") fail("当前身份没有该查询权限");
  if(data?.code!=="0"||data.datas==null) fail("教务响应不符合预期，未确认登录状态");
  return data;
}

// Private subprocess framing. Four-byte big-endian lengths precede raw bytes;
// the response length high bit denotes an error rather than school JSON.
async function* readQueryFrames(stream) {
  const header=Buffer.alloc(4);
  let headerUsed=0;
  let payload;
  let used=0;
  for await(const chunk of stream){
    let offset=0;
    while(offset<chunk.length){
      if(!payload){
        const n=Math.min(4-headerUsed,chunk.length-offset);
        chunk.copy(header,headerUsed,offset,offset+n);
        offset+=n;
        headerUsed+=n;
        if(headerUsed<4) continue;
        const len=header.readUInt32BE();
        if(len===0||len>maxQueryBytes)fail("查询帧长度无效");
        payload=Buffer.allocUnsafe(len);
        used=0;
        headerUsed=0;
      }
      const n=Math.min(payload.length-used,chunk.length-offset);
      chunk.copy(payload,used,offset,offset+n);
      used+=n;
      offset+=n;
      if(used===payload.length){
        yield payload;
        payload=undefined;
      }
    }
  }
  if(headerUsed||payload) fail("查询帧不完整");
}
function writeStdout(buf){
  return new Promise((resolve,reject)=>process.stdout.write(buf,err=>err?reject(err):resolve()));
}
async function serveRequests(api){
  const header=Buffer.alloc(4);
  for await(const payload of readQueryFrames(process.stdin)){
    let result;
    let error=false;
    try {result=await queryBytes(api,JSON.parse(payload));}
    catch(e){
      error=true;
      result=Buffer.from(e instanceof UserError?e.message:"教务请求失败，请检查网络和登录状态");
    }
    header.writeUInt32BE(result.length+(error?0x80000000:0));
    await writeStdout(header);
    await writeStdout(result);
  }
}

const attachmentLimit = maxResponseBytes;
const maxAttachmentCount = 64;
const safeId = /^[A-Za-z0-9_-]{1,160}$/u;
const digest = bytes => createHash("sha256").update(bytes).digest("hex");

async function readStdinJson() {
  let size=0;
  const chunks=[];
  for await (const chunk of process.stdin) {
    size+=chunk.length;
    if (size>maxQueryBytes) fail("查询参数超过 1 MiB");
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

function commandText(exe,args) {
  const result=spawnSync(exe,args,{encoding:"utf8",windowsHide:true,timeout:5000,maxBuffer:65536});
  return result.status===0?result.stdout.trim():"";
}

function executableFromCommand(command,weAreOnWindows=false) {
  const text=command.trim();
  if(text.startsWith('"')) return /^"([^"]+)"(?:\s|$)/u.exec(text)?.[1]??"";
  if(weAreOnWindows) return /^([^"]+?\.exe)(?:\s|$)/iu.exec(text)?.[1]??"";
  // Only take the executable. Never execute shell syntax or Desktop Entry flags.
  return /^(?:[^\s"';&|<>]+|\\ )+/u.exec(text)?.[0]?.replace(/\\ /gu," ")??"";
}

function desktopExecutable(desktop) {
  const section=desktop.split(/\r?\n\[/u).find(p=>p.startsWith("[Desktop Entry]")||p.startsWith("Desktop Entry]"));
  const exec=section?.split(/\r?\n/u).find(line=>line.startsWith("Exec="));
  return exec?executableFromCommand(exec.slice(5)):"";
}

function browserType(executable,desktopId="") {
  const app=basename(executable).toLowerCase().replace(/\.exe$/u,"");
  const id=desktopId.toLowerCase();
  if (/^(firefox(?:-bin|-esr|[ -]developer[ -]edition)?|librewolf|waterfox|zen(?:-bin)?)$/u.test(app)||/^firefox(?:_firefox)?\.desktop$/u.test(id))return "firefox";
  if (app==="safari"||app==="safari technology preview")return "safari";
  if (/^(google[ -]chrome(?:[ -](?:stable|beta|unstable|canary|dev))?|chrome(?: for testing)?|chromium(?:-browser)?|msedge|microsoft edge(?: beta| dev| canary)?|microsoft-edge(?:-stable|-beta|-dev)?|brave(?: browser|-browser|-browser-stable)?|vivaldi(?:-stable|-snapshot)?|opera|arc)$/u.test(app))return "chromium";
  return null;
}

async function resolveExecutable(name) {
  const paths=isAbsolute(name)?[name]:(process.env.PATH??"").split(delimiter).filter(isAbsolute).map(dir=>join(dir,name));
  for(const path of paths) {
    try {
      if(!(await stat(path)).isFile()) continue;
      await access(path,windows?fsConstants.F_OK:fsConstants.X_OK);
      return path;
    }
    catch {}
  }
  return null;
}

async function systemBrowser(){
  if(process.platform==="linux"){
    const desktop=commandText("xdg-mime",["query","default","x-scheme-handler/https"])
      ||commandText("xdg-settings",["get","default-web-browser"]);
    if(!/^[A-Za-z0-9._-]+\.desktop$/u.test(desktop)) fail("无法识别 Linux 的默认 HTTPS 浏览器；请检查默认应用或用 --browser-path");
    const home=process.env.XDG_DATA_HOME||join(homedir(),".local","share");
    const dataDirs=(process.env.XDG_DATA_DIRS||"/usr/local/share:/usr/share").split(":");
    for(const dir of [home,...dataDirs,"/var/lib/snapd/desktop","/var/lib/flatpak/exports/share",join(homedir(),".local/share/flatpak/exports/share")].filter(isAbsolute)){
      let entry;
      try {entry=await readFile(join(dir,"applications",desktop),"utf8");}catch {continue;}
      const exe=desktopExecutable(entry);
      if(!exe)break;
      const path=await resolveExecutable(exe);
      const family=path&&browserType(path,desktop);
      if(path&&family)return {path,family,source:"linux-https-handler"};
      fail("已找到 Linux 的默认浏览器，但这个启动方式不支持会话同步；可用 --browser-path 指定已安装的浏览器");
    }
    fail("找不到 Linux 默认浏览器的启动项；可用 --browser-path 指定浏览器");
  }
  if(process.platform==="darwin"){
    const source=`ObjC.import('AppKit');const u=$.NSURL.URLWithString('https://jwxt.neu.edu.cn/');const a=$.NSWorkspace.sharedWorkspace.URLForApplicationToOpenURL(u);ObjC.unwrap($.NSBundle.bundleWithURL(a).executablePath);`;
    const exe=commandText("/usr/bin/osascript",["-l","JavaScript","-e",source]);
    const path=isAbsolute(exe)?await resolveExecutable(exe):null;
    const family=path&&browserType(path);
    if(path&&family)return {path,family,source:"macos-https-handler"};
    fail("无法启动 macOS 的默认 HTTPS 浏览器；可用 --browser-path 指定已安装的浏览器可执行文件");
  }
  if(windows){
    const reg=join(process.env.SystemRoot||String.raw`C:\Windows`,"System32","reg.exe");
    const choice=commandText(reg,["query",String.raw`HKCU\Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice`,"/v","ProgId"]);
    const id=/^\s*ProgId\s+REG_SZ\s+([A-Za-z0-9._-]+)\s*$/imu.exec(choice)?.[1];
    // If there is no per-user override, query the registered HTTPS handler.
    {
      const row=commandText(reg,["query",`HKCR\\${id??"https"}\\shell\\open\\command`,"/ve"]);
      const line=/REG_(?:EXPAND_)?SZ\s+(.+)$/imu.exec(row)?.[1]??"";
      const exe=executableFromCommand(line,true).replace(/%([A-Za-z0-9_()]+)%/gu,(token,key)=>process.env[key]??token);
      const path=isAbsolute(exe)?await resolveExecutable(exe):null;
      const family=path&&browserType(path);
      if(path&&family)return {path,family,source:"windows-https-handler"};
    }
    fail("无法启动 Windows 的默认 HTTPS 浏览器；请检查默认应用或用 --browser-path");
  }
  fail("此平台不支持自动识别浏览器；可用 --browser-path 指定浏览器");
}

async function selectedBrowser(override) {
  if(!override) return systemBrowser();
  if(!isAbsolute(override)) fail("--browser-path 必须是浏览器可执行文件的绝对路径");
  const path=await resolveExecutable(override);
  const family=path&&browserType(path);
  if(!path||!family||(family==="safari"&&process.platform!=="darwin"))fail("指定路径不是可识别的浏览器可执行文件");
  return {path,family,source:"explicit-path"};
}

async function verifyAndSave(cookies) {
  const state={origins:[],cookies:sanitizeCookies(cookies)};
  if(!state.cookies.length)fail("默认浏览器没有已登录的教务会话");
  await query(state,probe);
  const bytes=Buffer.from(JSON.stringify(state));
  await atomicFile(dir,basename(file),windows?dpapi(bytes,true):bytes);
  console.log("已验证并保存默认浏览器当前的教务登录态。");
}

const messagePage=`<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<title>同步 NEU 教务登录</title><h1>同步 NEU 教务登录</h1>
<p>打开本浏览器的「NEU 教务登录同步」扩展，点击「同步当前教务会话」。</p>
<p>如果还没登录，在 <a href="${portal}" target="_blank" rel="noopener noreferrer">学校教务系统</a> 登录后，再回到本页。</p>
<p>窗口只在本机打开，不会读取密码或其他网站的 Cookie。</p></html>`;
const extensionOrigin=/^(?:chrome-extension:\/\/[a-p]{32}|moz-extension:\/\/[0-9a-f-]{36})$/u;
async function serveSessionImport(save,opened){
  const secret=randomBytes(32);
  let timer;
  let importing=false;
  let finished=false;
  let port;
  await new Promise((resolve,reject)=>{
    const finish=err=>{
      if(finished)return;
      finished=true;
      clearTimeout(timer);
      server.close();
      if(err)reject(err);else resolve();
    };
    const server=createServer(async (req,res)=>{
      const respond=(status,body="",headers={})=>{
        res.writeHead(status,{"Cache-Control":"no-store","Referrer-Policy":"no-referrer",
          "X-Content-Type-Options":"nosniff",...headers});
        res.end(body);
      };
      if(req.headers.host!==`127.0.0.1:${port}`)return respond(404);
      if(req.method==="GET"&&req.url==="/")
        return respond(200,messagePage,{"Content-Type":"text/html; charset=utf-8",
          "Content-Security-Policy":"default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"});
      const origin=req.headers.origin;
      if(req.url!=="/session"||typeof origin!=="string"||!extensionOrigin.test(origin))return respond(404);
      const cors={"Access-Control-Allow-Origin":origin,"Vary":"Origin"};
      if(req.method==="OPTIONS")return respond(204,"",{...cors,"Access-Control-Allow-Methods":"POST",
        "Access-Control-Allow-Headers":"authorization,content-type"});
      const token=/^Bearer ([a-f0-9]{64})$/u.exec(req.headers.authorization||"")?.[1];
      if(req.method!=="POST"||!token||!timingSafeEqual(Buffer.from(token,"hex"),secret))
        return respond(403,"同步授权无效",cors);
      if(finished||importing)return respond(409,"正在验证会话",cors);
      importing=true;
      try{
        const data=JSON.parse(await boundedBytes(req,65536,"同步会话超出大小限制"));
        await save(sanitizeCookies(data.cookies));
        respond(200,"教务登录态已同步",cors);
        finish();
      }catch(e){
        respond(400,e instanceof UserError?e.message:"同步失败；请检查浏览器登录状态",cors);
      }finally{importing=false;}
    });
    server.requestTimeout=30000;
    server.headersTimeout=10000;
    server.keepAliveTimeout=1000;
    server.once("error",finish);
    server.listen(0,"127.0.0.1",()=>{
      port=server.address().port;
      const url=`http://127.0.0.1:${port}/#neu-jw=${secret.toString("hex")}`;
      timer=setTimeout(()=>finish(new UserError("等待浏览器同步超时")),180000);
      Promise.resolve().then(()=>opened(url)).catch(finish);
    });
  });
}

async function signIn(browser){
  if(browser.family==="safari")fail("Safari 当前不能读取已有会话；请用 --browser-path 指定已安装同步扩展的浏览器");
  await serveSessionImport(verifyAndSave,url=>new Promise((resolve,reject)=>{
    const child=spawn(browser.path,[url],{stdio:"ignore",windowsHide:false});
    child.once("error",()=>reject(new UserError("无法打开默认浏览器")));
    child.once("spawn",()=>{
      child.unref();
      console.error("在默认浏览器的同步页点击「NEU 教务登录同步」扩展。");
      resolve();
    });
  }));
}

async function transportSelfTest(){
  const baseCookie={name:"DEMO",value:"fixture",path:"/jwapp",expires:-1};
  const cookies=[
    {...baseCookie,domain:"jwxt.neu.edu.cn"},
    {...baseCookie,domain:"neu.edu.cn"},
    {...baseCookie,domain:"example.org"},
  ];
  let saved=0;
  let assertion;
  let done;
  const clientDone=new Promise(resolve=>{done=resolve;});
  const served=serveSessionImport(async result=>{
    if(result.length!==1||result[0].value!=="fixture")fail("同步数据超出教务域");
    saved++;
  },async raw=>{
    const url=new URL(raw);
    const token=url.hash.slice("#neu-jw=".length);
    url.pathname="/session";
    url.hash="";
    const body=JSON.stringify({cookies});
    const goodOrigin="chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const req=(origin,t)=>fetch(url,{method:"POST",headers:{
      Origin:origin,Authorization:"Bearer "+t,"Content-Type":"application/json"
    },body});
    const invalidOrigin=await req("https://example.org",token);
    const invalidToken=await req(goodOrigin,"0".repeat(64));
    const accepted=await req(goodOrigin,token);
    assertion=invalidOrigin.status===404&&invalidToken.status===403&&accepted.status===200;
    await Promise.all([invalidOrigin,invalidToken,accepted].map(r=>r.text()));
    done();
  });
  await Promise.all([served,clientDone]);
  if(saved!==1||!assertion)fail("登录同步安全检查失败");
  const state={cookies:sanitizeCookies(cookies)};
  const spec={path:"/jwapp/sys/demo/list.do",method:"POST",params:[["A","例 &"]]};
  const body=await queryBytes(state,spec,async (url,init)=>{
    if(url.origin!==site||init.redirect!=="manual"||init.headers.Cookie!=="DEMO=fixture"
      ||init.body.toString()!=="A=%E4%BE%8B+%26")fail("教务请求边界自检失败");
    return new Response('{"code":"0","datas":{"demo":9007199254740993}}',{
      headers:{"Content-Type":"application/json","Set-Cookie":"DEMO=renewed; Path=/jwapp; Secure"}
    });
  });
  if(!body.includes("9007199254740993")||cookieHeader(state,"/jwapp/demo")!=="DEMO=renewed"
    ||cookieHeader(state,"/other"))fail("教务响应或 Cookie 路径约束自检失败");
}

async function framingSelfTest(){
  async function* chunks(){
    yield Buffer.from([0,0]);
    yield Buffer.from([0,3,0x61]);
    yield Buffer.from([0x62,0x63,0,0,0,1,0x64]);
  }
  const frames=[];
  for await(const bytes of readQueryFrames(chunks()))frames.push(bytes.toString());
  if(frames.join(",")!=="abc,d")fail("查询分帧自检失败");
  for(const bad of [Buffer.from([0,0,0,0]),Buffer.from([0,0,0,2,1]),Buffer.from([0,16,0,1])]){
    let rejected=false;
    try {for await(const _ of readQueryFrames([bad])) {}}
    catch(e){if(!(e instanceof UserError))throw e; rejected=true;}
    if(!rejected)fail("查询分帧未拒绝无效长度");
  }
}

async function browserSelfTest(){
  if(desktopExecutable('[Desktop Entry]\nExec="/opt/Chrome Browser/chrome" --other %U')!=="/opt/Chrome Browser/chrome"
    ||desktopExecutable("[Other]\nExec=/usr/bin/chromium")!==""
    ||executableFromCommand(String.raw`"C:\Program Files\Mozilla Firefox\firefox.exe" -osint -url "%1"`,true)!==String.raw`C:\Program Files\Mozilla Firefox\firefox.exe`
    ||browserType("firefox.exe")!=="firefox"||browserType("Safari")!=="safari"
    ||browserType("google-chrome-stable")!=="chromium"||browserType("Google Chrome")!=="chromium"
    ||browserType("Safari Technology Preview")!=="safari"||browserType("unknown")!==null)
      fail("默认浏览器解析自检失败");
  const root=await mkdtemp(join(tmpdir(),"neu-jw-browser-test-"));
  try {
    const mock=join(root,windows?"firefox.exe":"firefox");
    await writeFile(mock,"test only",{mode:0o700});
    const resolved=await selectedBrowser(mock);
    if(resolved.path!==mock||resolved.family!=="firefox"||resolved.source!=="explicit-path")
      fail("浏览器绝对路径解析自检失败");
    const bad=join(root,windows?"chrome.exe":"chrome");
    await mkdir(bad);
    if(await resolveExecutable(bad))fail("浏览器目录不应被当成可执行文件");
  } finally {await rm(root,{recursive:true,force:true});}
}

async function main(){
  if(!isAbsolute(root)) fail("XDG_STATE_HOME 必须是绝对路径");
  const mode=process.argv[2];
  if(mode==="runtime-self-test"){
    await browserSelfTest();
    await framingSelfTest();
    await transportSelfTest();
    if(windows){
      const probe=Buffer.from("neu-jw-runtime-smoke");
      const sealed=dpapi(probe,true);
      if(sealed.equals(probe)||!dpapi(sealed,false).equals(probe)) fail("DPAPI 自检失败");
    }
    return;
  }
  const browserOverride=process.argv[3];
  if(mode==="browser-info"){
    console.log(JSON.stringify(await selectedBrowser(browserOverride)));
    return;
  }
  if(mode==="login") await mkdir(dir,{recursive:true,mode:0o700});
  await check(dir,true);
  if(mode==="login") return signIn(await selectedBrowser(browserOverride));
  await check(file,false);
  if(mode==="logout"){
    await unlink(file);
    console.log("已移除 CLI 本地登录态，未注销其他浏览器。");
    return;
  }
  const bytes=await readFile(file);
  const saved=JSON.parse((windows?dpapi(bytes,false):bytes).toString("utf8"));
  const state={cookies:sanitizeCookies(saved.cookies)};
  {
    if(mode==="status"){
      await query(state,probe);
      console.log("教务登录态有效，已验证培养方案列表查询。");
    } else if(mode==="request"){
      await writeStdout(await queryBytes(state,await readStdinJson()));
    } else if(mode==="request-worker"){
      await serveRequests(state);
    } else if(mode==="message-attachments"){
      const data=await messageAttachments(state,state,await readStdinJson());
      process.stdout.write(JSON.stringify(data));
    } else fail("未知操作");
  }
}
main().catch(e=>{
  console.error(e instanceof UserError?e.message:e.code==="ENOENT"?"没有本地登录态，请先运行 neu-jw login":
    e.name==="TimeoutError"?"登录或查询超时":"操作失败，请检查浏览器、网络和学校登录状态");
  process.exitCode=1;
});
