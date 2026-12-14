import { createHash } from "node:crypto";
import { createReadStream } from "node:fs";
import { mkdir, mkdtemp, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dir, "..");
const cargo = Bun.TOML.parse(await Bun.file(join(root, "Cargo.toml")).text()) as {package:{version:string}};
const version = cargo.package.version;
const targets = {
  "linux-x64": "manylinux_2_39_x86_64",
  "linux-arm64": "manylinux_2_39_aarch64",
  "windows-x64": "win_amd64",
  "windows-arm64": "win_arm64",
  "macos-arm64": "macosx_15_0_arm64",
} as const;
const npmName = "@xingwangzhe/neu-jw";
const wheelName = "xingwangzhe_neu_jw";

function run(cmd: string[], cwd = root, env = process.env) {
  const result = Bun.spawnSync({cmd, cwd, env, stdout:"pipe", stderr:"pipe",timeout:300_000});
  if (result.exitCode !== 0) {
    throw Error(`${cmd[0]} ${cmd[1] ?? ""} failed: ${result.stderr.toString().trim()}`);
  }
  return result.stdout.toString().trim();
}
const exactTag = () => {
  if (process.env.GITHUB_REF_NAME !== "v"+version) throw Error("Registry tag does not match Cargo version");
};
const requireFiles = async (dir: string, files: string[], suffix: string) => {
  const found=(await readdir(dir)).filter(name=>name.endsWith(suffix)).sort();
  if(JSON.stringify(found)!==JSON.stringify([...files].sort()))
    throw Error(`Artifact manifest mismatch: expected ${files.join(", ")}; got ${found.join(", ")}`);
};
async function wheel() {
  const platform=process.env.NEU_JW_PLATFORM;
  if (!platform || !Object.hasOwn(targets,platform)) throw Error("Invalid wheel target");
  const key=platform as keyof typeof targets;
  const python=Bun.which("python")??Bun.which("python3");
  if(!python)throw Error("Python is required to verify wheel installation");
  const dir=join(root,"dist","pypi");
  await mkdir(dir,{recursive:true});
  const scratch=await mkdtemp(join(tmpdir(),"neu-jw-wheel-smoke-"));
  try{
    if (platform.startsWith("linux-")){
      const raw=join(scratch,"raw");
      await mkdir(raw);
      run(["bun","scripts/python-dist.ts","--platform",platform,"--out-dir",raw]);
      const files=(await readdir(raw)).filter(f=>f.endsWith(".whl"));
      if(files.length!==1)throw Error("Expected exactly one raw Linux wheel");
      run([python,"-m","pip","install","--disable-pip-version-check","auditwheel==6.8.2","patchelf==0.19.3.0"]);
      run([python,"-m","auditwheel","repair","--only-plat","--plat",targets[key],"-w",dir,join(raw,files[0])]);
    } else {
      run(["bun","scripts/python-dist.ts","--platform",platform,"--out-dir",dir]);
    }
    const file=`${wheelName}-${version}-py3-none-${targets[key]}.whl`;
    await requireFiles(dir,[file],".whl");
    const venv=join(scratch,"installed");
    run([python,"-m","venv",venv]);
    const win=process.platform==="win32";
    const bin=join(venv,win?"Scripts":"bin");
    const runtime=join(bin,win?"python.exe":"python");
    const launcher=join(bin,win?"neu-jw.exe":"neu-jw");
    run([runtime,"-m","pip","install","--no-index","--no-deps","--find-links",dir,`xingwangzhe-neu-jw==${version}`],scratch);
    const env={...process.env,NEU_JW_CACHE_DIR:join(scratch,"reference")};
    if(run([launcher,"--version"],scratch,env)!=="neu-jw "+version) throw Error("Installed wheel reports unexpected version");
    run([launcher,"bell-times","--offline"],scratch,env);
    console.log(`Verified installed ${file}`);
  }finally{await rm(scratch,{recursive:true,force:true});}
}
async function publishNpm() {
  exactTag();
  const dir=join(root,"registry","npm");
  const packages=[...Object.keys(targets).map(p=>`${npmName}-${p}`),npmName];
  const names=packages.map(p=>`${p.slice(1).replace("/","-")}-${version}.tgz`);
  await requireFiles(dir,names,".tgz");
  // Validate every tarball manifest before making the first public write.
  for (const [i,pkg] of packages.entries()){
    const manifest=JSON.parse(run(["tar","-xOf",join(dir,names[i]),"package/package.json"]));
    if(manifest.name!==pkg||manifest.version!==version)throw Error("Unexpected npm manifest in "+names[i]);
    if (pkg===npmName && packages.slice(0,-1).some(child=>manifest.optionalDependencies?.[child]!==version))
      throw Error("npm launcher dependencies do not match the platform versions");
  }
  for (const [i,pkg] of packages.entries()){
    const path=join(dir,names[i]);
    const lookup=Bun.spawnSync({cmd:["npm","view",`${pkg}@${version}`,"dist.integrity","--json"],cwd:root,stdout:"pipe",stderr:"pipe",timeout:90_000});
    if(lookup.exitCode===0 && lookup.stdout.toString().trim()){
      const hash=createHash("sha512");
      for await(const data of createReadStream(path))hash.update(data);
      if(JSON.parse(lookup.stdout.toString())!=="sha512-"+hash.digest("base64"))
        throw Error(`The existing ${pkg}@${version} does not match this tarball`);
      console.log(`${pkg}@${version} already published with matching digest`);
      continue;
    }
    if(lookup.exitCode!==0 && !/\bE404\b/.test(lookup.stderr.toString())) throw Error("Could not check npm version: "+pkg);
    console.log(run(["npm","publish",path,"--access","public",...(version.includes("-")?["--tag","next"]:[])]));
  }
}
const task=Bun.argv[2];
if(task==="wheel")await wheel();
else if(task==="publish-npm")await publishNpm();
else throw Error("Usage: bun scripts/registry-dist.ts wheel | publish-npm");
