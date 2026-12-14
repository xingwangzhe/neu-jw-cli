import {createHash} from "node:crypto";
import {createReadStream} from "node:fs";
import {mkdir, mkdtemp, open, readdir, readFile, rename, rm, stat} from "node:fs/promises";
import {basename, join, relative, resolve, sep} from "node:path";
import {tmpdir} from "node:os";
import {deflateRawSync} from "node:zlib";

const root = resolve(import.meta.dir, "..");
const platforms = {
  "linux-x64": "linux_x86_64",
  "linux-arm64": "linux_aarch64",
  "macos-arm64": "macosx_15_0_arm64",
  "windows-x64": "win_amd64",
  "windows-arm64": "win_arm64",
} as const;
const packageName = "xingwangzhe-neu-jw";
const moduleName = "xingwangzhe_neu_jw";
const args = new Map<string,string>();
for (let i = 2; i < Bun.argv.length; i += 2) {
  const flag = Bun.argv[i], v = Bun.argv[i + 1];
  if (!["--platform","--archive","--out-dir","--version"].includes(flag) || !v || args.has(flag))
    throw Error("Usage: bun scripts/python-dist.ts --platform TARGET [--archive FILE] [--out-dir DIR] [--version X.Y.Z]");
  args.set(flag,v);
}
const platform = args.get("--platform") as keyof typeof platforms;
if (!Object.hasOwn(platforms, platform)) throw Error("Unsupported Python wheel platform");
const cargo = Bun.TOML.parse(await Bun.file(join(root,"Cargo.toml")).text()) as {package:{version:string}};
const version = args.get("--version") ?? cargo.package.version;
if (!/^\d+\.\d+\.\d+$/.test(version)) throw Error("Expected a stable SemVer version");
const tag = `py3-none-${platforms[platform]}`;
const windows = platform.startsWith("windows-");
const bundle = "neu-jw-" + platform;
const archive = resolve(args.get("--archive") ?? join(root,"dist",bundle + (windows ? ".zip" : ".tar.gz")));
const out = resolve(args.get("--out-dir") ?? join(root,"dist","pypi"));
const archiveHash = createHash("sha256");
for await (const chunk of createReadStream(archive)) archiveHash.update(chunk);
if ((await readFile(archive+".sha256","utf8")).trim() !== `${archiveHash.digest("hex")}  ${basename(archive)}`)
  throw Error("Archive SHA-256 mismatch");

const tmp = await mkdtemp(join(tmpdir(),"neu-jw-wheel-"));
const filename = `${moduleName}-${version}-${tag}.whl`;
const info = `${moduleName}-${version}.dist-info`;
const dest = join(out,filename);
const partial = join(out,`.${filename}.${process.pid}.tmp`);
function run(cmd: string[], cwd: string) {
  const result = Bun.spawnSync({cmd,cwd,stdout:"pipe",stderr:"pipe",timeout:120_000});
  if (result.exitCode !== 0) throw Error(`${cmd[0]} failed: ${result.stderr.toString()}`);
  return result.stdout.toString();
}
function checkLeaf(path: string) {
  if (!/^[A-Za-z0-9_./ -]+$/.test(path) || path.split("/").some(x=>!x||x==="."||x===".."))
    throw Error(`Unsafe wheel member name: ${path}`);
}
async function * files(path: string): AsyncGenerator<string> {
  const entries = (await readdir(path,{withFileTypes:true})).sort((a,b)=>a.name.localeCompare(b.name));
  for (const entry of entries){
    const child=join(path,entry.name);
    if (entry.isDirectory()) yield* files(child);
    else if(entry.isFile()) yield child;
    else throw Error(`Unexpected non-regular archive member: ${entry.name}`);
  }
}
try {
  const list = run(["tar","-tf",archive],tmp).trimEnd().split(/\r?\n/);
  for (const name of list) {
    const leaf=name.replace(/\/$/,"");
    checkLeaf(leaf);
    if (leaf !== bundle && !leaf.startsWith(bundle+"/")) throw Error("Unexpected archive layout");
  }
  const details = run(["tar","-tvf",archive],tmp).trimEnd().split(/\r?\n/);
  if (details.length !== list.length || details.some(d=>!/^[-d]/.test(d))) {
    throw Error("Native archives must contain only regular files and directories");
  }
  // This consumes trusted CI-native archives that passed an independent digest check.
  run(["tar","-xf",archive],tmp);
  const base = join(tmp,bundle);
  const program = windows ? "neu-jw.exe" : "neu-jw";
  for (const path of [program,"neu-jw.bundle","runtime/login.js",windows?"runtime/node.exe":"runtime/node",
    "runtime/package.json","models/det.rten","models/rec.rten","models/dict.txt","reference/bell-times.json",
    ...(platform==="macos-arm64"?["runtime/neu-jw-webkit.app/Contents/MacOS/neu-jw-webkit"]:[])])
    if (!(await stat(join(base,path))).isFile()) throw Error(`Missing native payload: ${path}`);
  // Package on the matching runner so the archive and intended version are both exercised.
  const reported = run([join(base,program),"--version"],tmp).trim();
  if (reported !== `neu-jw ${version}`) throw Error(`Native version mismatch: ${reported}`);
  await mkdir(out,{recursive:true});
  const stream = await open(partial,"wx");
  let offset=0;
  const central: Buffer[]=[];
  const records: string[]=[];
  async function write(bytes: Buffer) {
    for(let sent=0;sent<bytes.length;){
      const {bytesWritten}=await stream.write(bytes,sent,bytes.length-sent,null);
      if(!bytesWritten) throw Error("Wheel write made no progress");
      sent+=bytesWritten;
    }
    offset+=bytes.length;
  }
  async function add(name: string, bytes: Buffer, mode=0o644, record=true) {
    checkLeaf(name);
    const member=Buffer.from(name);
    const packed=deflateRawSync(bytes,{level:6});
    const crc=Bun.hash.crc32(bytes);
    const local=Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50,0);
    local.writeUInt16LE(20,4); // ZIP 2.0
    local.writeUInt16LE(8,8); // deflate
    local.writeUInt16LE(33,12); // 1980-01-01
    local.writeUInt32LE(crc,14);
    local.writeUInt32LE(packed.length,18);
    local.writeUInt32LE(bytes.length,22);
    local.writeUInt16LE(member.length,26);
    const directory=Buffer.alloc(46);
    directory.writeUInt32LE(0x02014b50,0);
    directory.writeUInt16LE(0x0314,4); // Unix mode in external attributes
    local.copy(directory,6,4,28);
    directory.writeUInt32LE(((0o100000 | mode) << 16) >>> 0,38);
    directory.writeUInt32LE(offset,42);
    central.push(Buffer.concat([directory,member]));
    await write(local); await write(member); await write(packed);
    if(record)records.push(`${name},sha256=${createHash("sha256").update(bytes).digest("base64url")},${bytes.length}`);
  }
  try {
    await add(`${moduleName}/__init__.py`,await readFile(join(import.meta.dir,"python-dist-launcher.py")));
    for await (const path of files(base)) {
      const rel=relative(base,path).split(sep).join("/");
      const executable=rel===program||rel==="runtime/node"||rel.includes(".app/Contents/MacOS/");
      await add(`${moduleName}/native/${rel}`,await readFile(path),executable?0o755:0o644);
    }
    await add(`${info}/METADATA`,Buffer.from(
      `Metadata-Version: 2.4\nName: ${packageName}\nVersion: ${version}\nSummary: Read-only Northeastern University academic CLI\nRequires-Python: >=3.9\nProject-URL: Source, https://github.com/xingwangzhe/neu-jw-cli\n\n`));
    await add(`${info}/WHEEL`,Buffer.from(`Wheel-Version: 1.0\nGenerator: neu-jw bun wheel packer\nRoot-Is-Purelib: false\nTag: ${tag}\n`));
    await add(`${info}/entry_points.txt`,Buffer.from(`[console_scripts]\nneu-jw = ${moduleName}:main\n`));
    const record=`${info}/RECORD`;
    await add(record,Buffer.from(records.join("\n")+`\n${record},,\n`),0o644,false);
    const dirStart=offset;
    for(const entry of central)await write(entry);
    const dirSize=offset-dirStart;
    const end=Buffer.alloc(22);
    end.writeUInt32LE(0x06054b50,0);
    end.writeUInt16LE(central.length,8);
    end.writeUInt16LE(central.length,10);
    end.writeUInt32LE(dirSize,12);
    end.writeUInt32LE(dirStart,16);
    await write(end);
  } finally { await stream.close(); }
  await rename(partial,dest);
  console.log(dest);
} finally {
  await rm(partial,{force:true});
  await rm(tmp,{recursive:true,force:true});
}
