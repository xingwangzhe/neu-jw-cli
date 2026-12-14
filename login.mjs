// This app owns its isolated sign-in context. Never attach to the user's browser.
import { chromium, request } from "playwright-core";
import { mkdir, lstat, rename, unlink, readFile, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { join, isAbsolute } from "node:path";
import { randomUUID } from "node:crypto";

process.umask(0o077);
const root = process.env.XDG_STATE_HOME || join(homedir(), ".local/state");
const dir = join(root, "neu-jw");
const file = join(dir, "login.json");
const site = "https://jwxt.neu.edu.cn";
const portal = site + "/jwapp/sys/homeapp/home/index.html?av=&contextPath=/jwapp#/";
const probe = {path:"/jwapp/sys/pyfagl/modules/pyfacxcd/pyfacdxxcx.do", method:"POST",
  params:[["querySetting","[]"],["pageSize","10"],["pageNumber","1"]]};
const fail = message => {throw new UserError(message)};
class UserError extends Error {}

async function check(path, directory) {
  const s = await lstat(path);
  if (s.uid !== process.getuid() || (directory ? !s.isDirectory() : !s.isFile()) ||
      (s.mode & 0o777) !== (directory ? 0o700 : 0o600))
    fail("登录状态目录须为本人所有的 0700 目录，文件须为 0600 普通文件");
}
async function query(api, {path,method,params}) {
  if (!/^\/jwapp\/sys\/[a-zA-Z0-9_/]+\.do$/.test(path) || !["GET","POST"].includes(method))
    fail("查询参数错误");
  const values=Object.fromEntries(params);
  const response=await api.fetch(site+path, {
    method, timeout:25000, maxRedirects:0,
    headers:{Accept:"application/json","X-Requested-With":"XMLHttpRequest","Fetch-Api":"true"},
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
      await writeFile(tmp,JSON.stringify(state),{mode:0o600,flag:"wx"});
      await rename(tmp,file);
    } finally {await unlink(tmp).catch(()=>{})}
    console.log("已验证独立查询并保存教务登录态。");
  } finally {await browser.close()}
}

async function main(){
  if(!isAbsolute(root)) fail("XDG_STATE_HOME 必须是绝对路径");
  const mode=process.argv[2];
  if(mode==="login") await mkdir(dir,{recursive:true,mode:0o700});
  await check(dir,true);
  if(mode==="login") return signIn();
  await check(file,false);
  if(mode==="logout"){
    await unlink(file);
    console.log("已移除 CLI 本地登录态，未注销其他浏览器。");
    return;
  }
  const state=JSON.parse(await readFile(file,"utf8"));
  const api=await request.newContext({storageState:state});
  try {
    if(mode==="status"){
      await query(api,probe);
      console.log("教务登录态有效，已验证培养方案列表查询。");
    } else if(mode==="request"){
      const data=await query(api,JSON.parse(await Bun.stdin.text()));
      process.stdout.write(JSON.stringify(data));
    } else fail("未知操作");
  } finally {await api.dispose()}
}
main().catch(e=>{
  console.error(e instanceof UserError?e.message:e.code==="ENOENT"?"没有本地登录态，请先运行 neu-jw login":
    e.name==="TimeoutError"?"登录或查询超时":"操作失败，请检查 Chrome、网络和学校登录状态");
  process.exitCode=1;
});
