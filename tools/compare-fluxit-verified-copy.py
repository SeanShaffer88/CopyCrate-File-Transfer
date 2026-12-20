"""Offline, bounded verified-copy comparison using only new synthetic fixtures."""
import argparse, hashlib, json, os, statistics, subprocess, tempfile, time, zipfile
from pathlib import Path

def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()

def snapshot(root):
    return {str(p.relative_to(root)): digest(p) for p in sorted(root.rglob("*")) if p.is_file()}

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--zip",type=Path,required=True)
    p.add_argument("--sha256",required=True)
    p.add_argument("--scratch",type=Path,required=True)
    p.add_argument("--runs",type=int,choices=(1,2,3),default=3)
    a=p.parse_args()
    if os.name!="nt" or digest(a.zip)!=a.sha256.lower():
        raise SystemExit("The reviewed Windows ZIP and its exact digest are required.")
    scratch=a.scratch.resolve(strict=True)
    if not scratch.is_dir() or not scratch.drive:
        raise SystemExit("Use an ordinary local scratch folder.")
    trial=Path(tempfile.mkdtemp(prefix="fluxit-bench-",dir=scratch)).resolve(strict=True)
    if trial.parent!=scratch:
        raise SystemExit("Unexpected fixture location.")
    cli=trial/"copycrate.exe"
    with zipfile.ZipFile(a.zip) as z:
        info=z.getinfo("copycrate.exe")
        if info.file_size>12*1024*1024: raise SystemExit("Executable member exceeds the bound.")
        cli.write_bytes(z.read(info))
        build=json.loads(z.read("BUILD.json"))
        if digest(cli)!=build["binary_sha256"]["copycrate.exe"]:
            raise SystemExit("Executable does not match BUILD.json.")
    robocopy=Path(os.environ["SystemRoot"])/"System32"/"robocopy.exe"
    spec={"small":(256,8192),"large":(1,32*1024*1024)}
    measurements={}
    for label,(count,size) in spec.items():
        source=trial/label/"source"
        source.mkdir(parents=True)
        for i in range(count):
            block=hashlib.sha256(f"fluxit:{label}:{i}".encode()).digest()
            (source/f"file-{i:04}.bin").write_bytes(block*(size//len(block)))
        before=snapshot(source)
        samples={"fluxit":[],"robocopy":[]}
        for n in range(a.runs):
            for name in (("fluxit","robocopy") if n%2==0 else ("robocopy","fluxit")):
                dest=trial/label/f"{name}-{n}";dest.mkdir()
                if name=="fluxit":
                    command=[cli,"--source",source,"--destination",dest,"--workers","4"]
                    valid={0};target=dest/source.name
                else:
                    command=[robocopy,source,dest,"/E","/MT:4","/R:0","/W:0","/NFL","/NDL","/NP"]
                    valid={1};target=dest
                start=time.perf_counter()
                result=subprocess.run(command,cwd=trial,capture_output=True,timeout=45)
                copy=time.perf_counter()-start
                if result.returncode not in valid: raise RuntimeError(f"{name} exit {result.returncode}")
                if snapshot(target)!=before: raise RuntimeError(f"{name} destination differs")
                end_to_end=time.perf_counter()-start
                if snapshot(source)!=before: raise RuntimeError("Fixture source changed")
                samples[name].append({"copy_s":round(copy,3),"copy_and_independent_sha256_s":round(end_to_end,3)})
        measurements[label]={
            "files":count,"bytes":count*size,"samples":samples,
            "median_verified_s":{n:statistics.median(x["copy_and_independent_sha256_s"] for x in rows) for n,rows in samples.items()}
        }
    print(json.dumps({"commit":build["commit"],"package_sha256":a.sha256,"fixture":str(trial),
        "limits":"Cached synthetic local copy only. No cold-cache, CPU, SMB, ReFS, or undo proof. Fluxit also verifies during copy; the independent SHA-256 pass is identical for both. Alternating order is not a cache reset. Fixture retained for inspection.",
        "measurements":measurements},indent=2))

if __name__=="__main__":main()
