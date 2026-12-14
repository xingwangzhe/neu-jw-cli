import {createHash, randomUUID} from "node:crypto";
import {createReadStream} from "node:fs";
import {chmod, copyFile, cp, mkdir, mkdtemp, readFile, rename, rm, writeFile} from "node:fs/promises";
import {basename, dirname, join, resolve} from "node:path";
import {tmpdir} from "node:os";

const root = resolve(import.meta.dir, "..");
const releasePlatforms = ["linux-x64", "linux-arm64", "macos-arm64", "windows-x64", "windows-arm64"];
const buildPlatforms = [...releasePlatforms, "macos-x64"];
const windows = process.platform === "win32";
const exe = windows ? ".exe" : "";
const models = {
  "det.rten": "ca1f0196d2a2da2b485e2cda6aaf5ba02258ac71127d577c8a77a75e89b67605",
  "dict.txt": "c5cbe34ef40c29c4df07ed012bf96569cb69a2d2a01a07027e9f13cb832bd9cd",
  "rec.rten": "6c94c6b42c43a39d11cf3dd1267199ba04a11afe9de43632daa6f3983b365a9b",
};
const modelBase = "https://huggingface.co/byrizki/rusto-models/resolve/7cde0edc638527d8c1b716ed5bfea73c7233830b/ppocrv6-tiny";
function run(cmd: string[], cwd = root, env = process.env, expected = 0) {
  const res = Bun.spawnSync({cmd, cwd, env, stdout:"pipe", stderr:"pipe", timeout:300_000});
  if (res.exitCode !== expected) throw Error(`${cmd[0]} ${cmd[1] ?? ""}: ${res.stderr.toString()}`);
  return res;
}
async function sha(path: string) {
  const digest = createHash("sha256");
  for await (const bytes of createReadStream(path)) digest.update(bytes);
  return digest.digest("hex");
}
async function download(url: string, limit: number) {
  const response = await fetch(url, {signal: AbortSignal.timeout(60_000)});
  if (!response.ok || !response.body) throw Error(`Download failed: ${response.status}`);
  const parts: Uint8Array[] = [];
  let size = 0;
  for await (const part of response.body) {
    size += part.byteLength;
    if (size > limit) throw Error("Download exceeds size limit");
    parts.push(part);
  }
  return Buffer.concat(parts);
}
async function modelAssets() {
  const dir = join(root,"models");
  await mkdir(dir,{recursive:true});
  for (const [name, hash] of Object.entries(models)) {
    const path = join(dir,name);
    if (await sha(path).catch(()=>null) === hash) continue;
    const bytes = await download(`${modelBase}/${name}`,16*1024*1024);
    if (createHash("sha256").update(bytes).digest("hex") !== hash) throw Error(`Unexpected hash for ${name}`);
    const staged = join(dir, randomUUID());
    try { await writeFile(staged,bytes,{flag:"wx"}); await rename(staged,path); }
    finally { await rm(staged,{force:true}); }
  }
}
async function webkit(runtime: string) {
  if (process.platform !== "darwin") throw Error("Build the WebKit helper on macOS");
  const app = join(runtime,"neu-jw-webkit.app");
  const bin = join(app,"Contents","MacOS","neu-jw-webkit");
  await mkdir(dirname(bin),{recursive:true});
  await copyFile(join(root,"macos","Info.plist"),join(app,"Contents","Info.plist"));
  run(["xcrun","swiftc","-O","-swift-version","5","-parse-as-library","-framework","AppKit","-framework","WebKit",
    join(root,"macos","NeuJwWebKit.swift"),"-o",bin],root,{...process.env,MACOSX_DEPLOYMENT_TARGET:"12.0"});
  run(["codesign","--force","--sign","-","--timestamp=none",app]);
  run(["codesign","--verify","--strict",app]);
  run([bin,"--self-test"]);
}
async function runtimeBuild(outdir: string) {
  const result = await Bun.build({entrypoints:[join(root,"login.ts")],outdir,target:"node",format:"esm",splitting:true});
  if (!result.success) throw Error(result.logs.map(x=>x.message).join("\n"));
  await copyFile(join(root,"package.json"),join(outdir,"package.json"));
}
const archiveName = (platform: string) => `neu-jw-${platform}.${platform.startsWith("windows-")?"zip":"tar.gz"}`;
async function pack(platform: string) {
  const arch = platform.split("-").at(-1);
  const os = {darwin:"macos",win32:"windows",linux:"linux"}[process.platform];
  if (!buildPlatforms.includes(platform) || platform !== `${os}-${process.arch}`) throw Error("Build on the exact target OS and architecture");
  await modelAssets();
  const out = join(root,"dist");
  await mkdir(out,{recursive:true});
  const tmp = await mkdtemp(join(tmpdir(),"neu-jw-dist-"));
  try {
    const parent = join(tmp,"中文 打包测试");
    const name = `neu-jw-${platform}`, stage = join(parent,name), runtime = join(stage,"runtime");
    await mkdir(runtime,{recursive:true});
    await writeFile(join(stage,"neu-jw.bundle"),"NEU-JW portable layout v1\n");
    const metadata = JSON.parse(run(["cargo","metadata","--locked","--no-deps","--format-version","1"]).stdout.toString()) as {target_directory:string};
    const program = join(stage,"neu-jw"+exe);
    await copyFile(join(metadata.target_directory,"release",basename(program)),program);
    const node = Bun.which("node");
    if (!node || run([node,"-p","process.arch"]).stdout.toString().trim() !== arch) throw Error("Missing native Node runtime");
    const version = run([node,"--version"]).stdout.toString().trim();
    const bundleNode = join(runtime,"node"+exe);
    await copyFile(node,bundleNode);
    if (!windows) await Promise.all([chmod(program,0o755),chmod(bundleNode,0o755)]);
    await runtimeBuild(runtime);
    if (os === "macos") await webkit(runtime);
    await cp(join(root,"licenses"),join(stage,"licenses"),{recursive:true});
    await copyFile(join(root,"README.md"),join(stage,"README.md"));
    await writeFile(join(stage,"licenses","Node-LICENSE.txt"),await download(`https://raw.githubusercontent.com/nodejs/node/${version}/LICENSE`,1024*1024));
    await cp(join(root,"data","reference"),join(stage,"reference"),{recursive:true});
    await mkdir(join(stage,"models"));
    for (const asset of Object.keys(models)) await copyFile(join(root,"models",asset),join(stage,"models",asset));
    run([bundleNode,join(runtime,"login.js"),"runtime-self-test"],tmp);
    run([program,"--version"],tmp);
    run([program,"calendar","--help"],tmp);
    await mkdir(join(stage,"completions"));
    for (const [shell,file] of [["bash","neu-jw.bash"],["zsh","_neu-jw"],["fish","neu-jw.fish"],["powershell","neu-jw.ps1"]]) {
      const completion = run([program,"completions",shell],tmp).stdout;
      if (!completion.includes("calendar") || !completion.includes("teacher-week")) throw Error(`Missing ${shell} completions`);
      await writeFile(join(stage,"completions",file),completion);
    }
    const blank = join(tmp,"中文 空登录状态");
    await mkdir(blank);
    const env = {...process.env,XDG_STATE_HOME:blank,NEU_JW_CACHE_DIR:join(tmp,"reference-config")};
    run([program,"--init-cache"],tmp,env);
    run([program,"bell-times","--offline"],tmp,env);
    run([program,"room-directory","--offline","--contains","B"],tmp,env);
    if (!run([program,"status"],tmp,env,1).stderr.includes("neu-jw login")) throw Error("Missing no-session diagnostic");
    const calendar = JSON.parse(run([program,"calendar","--official","--image",join(root,"fixtures","calendar-ocr-demo.png"),"--format","json"],tmp,env).stdout.toString());
    if (calendar.source!=="local-calendar-image" || !calendar.grid_verified ||
        JSON.stringify(calendar.red_weekdays_pending_notice)!=='["2026-10-01"]' ||
        !calendar.date_ranges.some((r:{name:string;start_date:string;end_date:string})=>r.name==="寒假" && r.start_date==="2027-01-17" && r.end_date==="2027-02-27")) throw Error("Calendar OCR smoke test failed");
    const archive = join(out,archiveName(platform));
    await rm(archive,{force:true});
    // The Windows bsdtar argv may use a legacy codepage. Unicode is passed
    // only as the process working directory, not as an argv path.
    const stagedArchive = archiveName(platform);
    run(["tar",windows?"-acf":"-czf",stagedArchive,name],parent);
    await copyFile(join(parent,stagedArchive),archive);
    await writeFile(archive+".sha256",`${await sha(archive)}  ${basename(archive)}\n`);
    console.log(archive);
  } finally { await rm(tmp,{recursive:true,force:true}); }
}
async function release() {
  const cargo = Bun.TOML.parse(await Bun.file(join(root,"Cargo.toml")).text()) as {package:{version:string}};
  const {GITHUB_REF_NAME:tag,GITHUB_REPOSITORY:repo,GITHUB_RUN_ID:id} = process.env;
  if (!tag || !repo || !id || !/^v\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(tag) || tag !== "v"+cargo.package.version) throw Error("Tag does not match Cargo version");
  const tmp = await mkdtemp(join(tmpdir(),"neu-jw-release-"));
  try {
    run(["gh","run","download",id,"--repo",repo,"--pattern","neu-jw-*","--dir",tmp]);
    const files: string[] = [];
    for (const platform of releasePlatforms) {
      const name = archiveName(platform), path = join(tmp,"neu-jw-"+platform,name);
      const expected = `${await sha(path)}  ${name}`;
      if ((await readFile(path+".sha256","utf8")).trim() !== expected) throw Error(`Checksum mismatch: ${name}`);
      files.push(path,path+".sha256");
    }
    run(["gh","release","create",tag,"--repo",repo,"--verify-tag","--generate-notes",...(tag.includes("-")?["--prerelease"]:[]),...files]);
  } finally { await rm(tmp,{recursive:true,force:true}); }
}
const [command,flag,value] = Bun.argv.slice(2);
if (command==="models") await modelAssets();
else if (command==="macos-helper") await webkit(join(root,"target","webkit"));
else if (command==="package"&&flag==="--platform"&&value) await pack(value);
else if (command==="release") await release();
else throw Error("Usage: bun scripts/dist.ts models | macos-helper | package --platform <target> | release");
