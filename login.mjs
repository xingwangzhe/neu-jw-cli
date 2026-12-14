// This app owns its isolated sign-in context. Never attach to the user's browser.
import { chromium, request } from "playwright-core";
import { mkdir, lstat, rename, unlink, readFile, writeFile, open, access, stat, mkdtemp, rm } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import { join, isAbsolute, basename, delimiter } from "node:path";
import { spawn, spawnSync } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { createServer } from "node:net";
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
  if (/^(firefox(?:-bin|-esr|-developer-edition)?|librewolf|waterfox|zen(?:-bin)?)$/u.test(app)||/^firefox(?:_firefox)?\.desktop$/u.test(id))return "firefox";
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
      fail("已找到 Linux 的默认浏览器，但这个启动方式不支持隔离登录；可用 --browser-path 指定已安装的浏览器");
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

async function freeLoopbackPort() {
  const server=createServer();
  return new Promise((resolve,reject)=>{
    server.once("error",reject);
    server.listen(0,"127.0.0.1",()=>{
      const port=server.address().port;
      server.close(err=>err?reject(err):resolve(port));
    });
  });
}

async function webDriverState(browser) {
  const safari=browser.family==="safari";
  const preview=safari&&browser.path.includes("Safari Technology Preview.app");
  const driver=safari
    ? (preview?join(browser.path.split("/Contents/")[0],"Contents","MacOS","safaridriver"):"/usr/bin/safaridriver")
    : await resolveExecutable(windows?"geckodriver.exe":"geckodriver");
  if(!driver)fail("Firefox 登录需要将 Mozilla geckodriver 安装到 PATH");
  const port=await freeLoopbackPort();
  const args=safari?["--port",String(port)]:["--host","127.0.0.1","--port",String(port)];
  const child=spawn(driver,args,{windowsHide:true,stdio:"ignore"});
  let startError=null;
  child.on("error",e=>{startError=e;});
  const local=`http://127.0.0.1:${port}`;
  let session;
  const webdriver=async(path,method="GET",payload,timeout=6000)=>{
    const res=await fetch(local+path,{method,redirect:"error",signal:AbortSignal.timeout(timeout),
      ...(payload===undefined?{}:{headers:{"Content-Type":"application/json"},body:JSON.stringify(payload)})});
    const body=await res.json();
    if(!res.ok||body?.value?.error)throw Error("WebDriver command failed");
    return body.value;
  };
  try {
    let ready=false;
    for(let i=0;i<60&&!ready;i++){
      if(startError||child.exitCode!==null)break;
      ready=await webdriver("/status","GET",undefined,750).then(v=>v?.ready!==false).catch(()=>false);
      if(!ready)await sleep(200);
    }
    if(!ready)fail(safari?"Safari 无法启动自动化；请先启用远程自动化":"Firefox geckodriver 未启动");
    const alwaysMatch=safari?{browserName:preview?"Safari Technology Preview":"safari"}:
      {browserName:"firefox","moz:firefoxOptions":{binary:browser.path}};
    try{session=(await webdriver("/session","POST",{capabilities:{alwaysMatch}},45000))?.sessionId;}catch{
      fail(safari?"Safari 无法创建隔离窗口；请检查「允许远程自动化」":"Firefox 无法创建隔离窗口；请检查 Firefox 与 geckodriver 是否匹配");
    }
    if(typeof session!=="string"||!safeId.test(session))fail("浏览器驱动未提供有效的会话");
    await webdriver(`/session/${session}/timeouts`,"POST",{pageLoad:30000});
    await webdriver(`/session/${session}/url`,"POST",{url:portal},35000);
    const deadline=Date.now()+300000;
    while(Date.now()<deadline){
      const url=await webdriver(`/session/${session}/url`);
      if(typeof url==="string"&&new URL(url).origin===site){
        const ready=await webdriver(`/session/${session}/execute/sync`,"POST",{
          script:"return Boolean(document.body && document.body.innerText.includes('我的应用'));",args:[]});
        if(ready){
          const cookies=await webdriver(`/session/${session}/cookie`);
          if(!Array.isArray(cookies))fail("浏览器未返回会话 Cookie");
          return {origins:[],cookies:cookies.map(c=>({
            name:c.name,value:c.value,domain:c.domain,path:c.path||"/",
            expires:c.expiry??-1,httpOnly:Boolean(c.httpOnly),secure:Boolean(c.secure),
            sameSite:["Strict","Lax","None"].includes(c.sameSite)?c.sameSite:"Lax"
          }))};
        }
      }
      await sleep(700);
    }
    fail("等待学校登录超时，请完成统一认证后再试");
  }finally{
    if(typeof session==="string"&&safeId.test(session))
      await webdriver(`/session/${session}`,"DELETE",undefined,4000).catch(()=>{});
    child.kill();
  }
}

async function verifyAndSave(state) {
  // Keep the school's application session only; no SSO cookies or browser local storage.
  state.cookies=state.cookies.filter(c=>typeof c.domain==="string"&&c.domain.replace(/^\./u,"")==="jwxt.neu.edu.cn");
  state.origins=[];
  const independent=await request.newContext({storageState:state});
  try {await query(independent,probe)} finally {await independent.dispose()}
  const bytes=Buffer.from(JSON.stringify(state));
  await atomicFile(dir,basename(file),windows?dpapi(bytes,true):bytes);
  console.log("已验证独立查询并保存教务登录态。");
}

async function signIn(browser){
  console.error("请在专用窗口自行完成学校登录，看到终端成功提示前请勿关窗。");
  if(browser.family!=="chromium") return verifyAndSave(await webDriverState(browser));
  const launch=await chromium.launch({executablePath:browser.path,headless:false,chromiumSandbox:true,timeout:20000})
    .catch(()=>fail("无法启动浏览器的隔离会话；请确认浏览器、桌面会话和系统沙箱可用"));
  try {
    const context=await launch.newContext();
    const page=await context.newPage();
    await page.goto(portal,{waitUntil:"commit",timeout:30000});
    await page.getByText("我的应用",{exact:true}).first().waitFor({state:"visible",timeout:300000});
    if(new URL(page.url()).origin!==site) fail("未返回学校教务门户");
    await verifyAndSave(await context.request.storageState());
  } finally {await launch.close()}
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
    e.name==="TimeoutError"?"登录或查询超时":"操作失败，请检查浏览器、网络和学校登录状态");
  process.exitCode=1;
});
