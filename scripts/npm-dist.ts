import {chmod, copyFile, mkdir, mkdtemp, rename, rm, writeFile} from "node:fs/promises";
import {createHash} from "node:crypto";
import {createReadStream} from "node:fs";
import {basename, dirname, join, resolve} from "node:path";
import {tmpdir} from "node:os";

const root = resolve(import.meta.dir, "..");
const out = resolve(process.env.NEU_JW_NPM_OUT ?? join(root, "dist", "npm"));
const target = {
  "linux-x64": ["linux", "x64"],
  "linux-arm64": ["linux", "arm64"],
  "macos-arm64": ["darwin", "arm64"],
  "windows-x64": ["win32", "x64"],
  "windows-arm64": ["win32", "arm64"],
} as const;
const config = Bun.TOML.parse(await Bun.file(join(root,"Cargo.toml")).text()) as {package: {version: string}};
const version = config.package.version;
const name = "@xingwangzhe/neu-jw";
const common = {
  version, description: "Read-only Northeastern University timetable and academic data CLI",
  repository: { type: "git", url: "git+https://github.com/xingwangzhe/neu-jw-cli.git" },
  publishConfig: { access: "public", registry: "https://registry.npmjs.org/" },
};

function run(cmd: string[], cwd: string, env = process.env) {
  const p = Bun.spawnSync({cmd,cwd,env,stdout:"pipe",stderr:"pipe",timeout:300_000});
  if (p.exitCode !== 0) throw Error(cmd[0] + ": " + p.stderr.toString());
  return p.stdout.toString();
}
const node = Bun.which("node");
const npm = process.platform === "win32" && node
  ? [node, join(dirname(node), "node_modules", "npm", "bin", "npm-cli.js")]
  : ["npm"];
async function pack(dir: string, manifest: {name: string;files: string[]}) {
  await writeFile(join(dir,"package.json"),JSON.stringify(manifest,null,2)+"\n");
  type Packed = {filename: string; files: {path: string}[]};
  const report = JSON.parse(run([...npm,"pack","--ignore-scripts","--json","--pack-destination",out],dir)) as Packed[] | Record<string,Packed>;
  const result = Array.isArray(report) ? report[0] : report[manifest.name];
  const paths = result?.files.map(f=>f.path) ?? [];
  const required = manifest.files[0]==="bundle"
    ? ["bundle/neu-jw.bundle", "bundle/runtime/login.js", "bundle/models/det.rten", "bundle/reference/bell-times.json",
      process.platform==="win32"?"bundle/neu-jw.exe":"bundle/neu-jw",
      process.platform==="win32"?"bundle/runtime/node.exe":"bundle/runtime/node",
      ...(process.platform==="darwin"?["bundle/runtime/neu-jw-webkit.app/Contents/MacOS/neu-jw-webkit"]:[])]
    : ["neu-jw.js"];
  if (!result || required.some(path=>!paths.includes(path))) throw Error("npm pack omitted a required runtime file");
  return result.filename;
}

const tmp = await mkdtemp(join(tmpdir(),"neu-jw-npm-"));
try {
  const [mode,p,archiveArg] = Bun.argv.slice(2);
  await mkdir(out,{recursive:true});
  if (mode==="main" && !p) {
    await copyFile(join(root,"packaging","npm","neu-jw.js"),join(tmp,"neu-jw.js"));
    await copyFile(join(root,"packaging","npm","README.md"),join(tmp,"README.md"));
    await chmod(join(tmp,"neu-jw.js"),0o755);
    const optionalDependencies = Object.fromEntries(Object.keys(target).map(key=>[name+"-"+key,version]));
    console.log(await pack(tmp,{...common,name,type:"module",engines:{node:">=20"},bin:{"neu-jw":"./neu-jw.js"},files:["neu-jw.js"],optionalDependencies}));
  } else if (mode==="smoke" && p && Object.hasOwn(target,p) && node) {
    const packageFile = (suffix: string) => join(out,"xingwangzhe-neu-jw"+suffix+"-"+version+".tgz");
    await writeFile(join(tmp,"package.json"), '{"private":true}');
    const requestedTarballs = new Set<string>();
    // Serve the five package manifests locally. Only the matching native
    // tarball exists: requesting any other binary is a selection failure.
    const registry = Bun.serve({
      hostname: "127.0.0.1", port: 0,
      fetch(request, server) {
        const path = decodeURIComponent(new URL(request.url).pathname);
        if (path.startsWith("/bundle/")) {
          const platform = path.slice("/bundle/".length);
          requestedTarballs.add(platform);
          return platform === p
            ? new Response(Bun.file(packageFile("-"+p)))
            : new Response(null, {status: 404});
        }
        const platform = path.slice(("/"+name+"-").length);
        if (!path.startsWith("/"+name+"-") || !Object.hasOwn(target,platform))
          return new Response(null,{status:404});
        const [os,cpu] = target[platform as keyof typeof target];
        const child = name+"-"+platform;
        return Response.json({name:child,"dist-tags":{latest:version},versions:{
          [version]:{name:child,version,os:[os],cpu:[cpu],...(os==="linux"?{libc:["glibc"]}:{}),
            dist:{tarball:new URL("/bundle/"+platform,server.url).href}},
        }});
      },
    });
    try {
      await writeFile(join(tmp,".npmrc"),`@xingwangzhe:registry=${registry.url.href}\n`);
      const install = Bun.spawn({
        cmd:[...npm,"install","--ignore-scripts","--no-audit","--no-fund","--fetch-retries=0",
          "--fetch-timeout=30000","--cache",join(tmp,"npm-cache"),"--registry",registry.url.href,packageFile("")],
        cwd:tmp, stdout:"pipe", stderr:"pipe", timeout:120_000,
      });
      const [stdout,stderr,code] = await Promise.all([
        new Response(install.stdout).text(),new Response(install.stderr).text(),install.exited,
      ]);
      if (code!==0) throw Error("npm auto-selection failed: "+stdout+stderr);
      if (requestedTarballs.size!==1 || !requestedTarballs.has(p))
        throw Error("Wrong tarball selection: "+[...requestedTarballs].join(", "));
    } finally { await registry.stop(true); }
    const scope=join(tmp,"node_modules","@xingwangzhe");
    const launcher=join(scope,"neu-jw","neu-jw.js");
    const runtime=join(scope,"neu-jw-"+p,"bundle","runtime");
    const bundledNode=join(runtime,process.platform==="win32"?"node.exe":"node");
    const env = {...process.env,NEU_JW_CACHE_DIR:join(tmp,"cache")};
    if (run([node,launcher,"--version"],tmp,env).trim()!=="neu-jw "+version) throw Error("npm launcher version mismatch");
    run([node,launcher,"bell-times","--offline"],tmp,env);
    run([bundledNode,join(runtime,"login.js"),"runtime-self-test"],tmp,env);
    console.log("npm selected the correct platform package and verified the CLI for "+p);
  } else if (mode==="platform" && p && Object.hasOwn(target,p)) {
    const [os,cpu] = target[p as keyof typeof target];
    if (os !== process.platform || cpu !== process.arch) throw Error("Platform bundle must be tested on a matching runner");
    const archive = resolve(archiveArg ?? join(root,"dist", "neu-jw-"+p+(os==="win32"?".zip":".tar.gz")));
    const hash = createHash("sha256");
    for await (const chunk of createReadStream(archive)) hash.update(chunk);
    const expected = hash.digest("hex")+"  "+basename(archive);
    if ((await Bun.file(archive+".sha256").text()).trim()!==expected) throw Error("Bundle SHA-256 mismatch");
    const stagedArchive = os==="win32"?"payload.zip":"payload.tar.gz";
    await copyFile(archive,join(tmp,stagedArchive));
    run(["tar","-xf",stagedArchive],tmp);
    await rm(join(tmp,stagedArchive));
    const dir = join(tmp,"bundle");
    await rename(join(tmp,"neu-jw-"+p),dir);
    const binary = join(dir,os==="win32"?"neu-jw.exe":"neu-jw");
    const check = () => {
      const env = {...process.env, NEU_JW_CACHE_DIR:join(tmp,"cache")};
      if (run([binary,"--version"],tmp,env).trim()!=="neu-jw "+version) throw Error("Bundle version does not match Cargo");
      run([binary,"bell-times","--offline"],tmp,env);
    };
    check();
    console.log(await pack(tmp,{...common,name:name+"-"+p,os:[os],cpu:[cpu],...(os==="linux"?{libc:["glibc"]}:{}),files:["bundle"]}));
  } else {
    throw Error("Usage: bun scripts/npm-dist.ts main | platform <platform> [archive] | smoke <platform>");
  }
} finally {
  await rm(tmp,{recursive:true,force:true});
}
