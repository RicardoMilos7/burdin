"""Measure checked, prebuilt executables; never include compilation in program runtime."""
import argparse
import json
import os
from pathlib import Path
import statistics
import tempfile
import time

def one(binary, expected, work):
    out, err = work/"out", work/"err"
    actions = [(os.POSIX_SPAWN_OPEN, fd, str(p), os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
               for fd,p in [(1,out),(2,err)]]
    t = time.perf_counter()
    _, status, usage = os.wait4(os.posix_spawn(binary, [binary], os.environ, file_actions=actions), 0)
    ms = (time.perf_counter()-t)*1000
    if os.waitstatus_to_exitcode(status) or out.read_bytes() != expected or err.read_bytes():
        raise RuntimeError(f"{binary} did not produce only the expected output")
    return {"wall_ms":ms,"cpu_ms":1000*(usage.ru_utime+usage.ru_stime),"max_rss_kib":usage.ru_maxrss}

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline",type=Path)
    parser.add_argument("candidate",type=Path)
    parser.add_argument("expected",type=Path)
    parser.add_argument("output",type=Path)
    parser.add_argument("--rounds",type=int,default=11)
    a=parser.parse_args()
    if a.rounds < 1:
        parser.error("--rounds must be positive")
    binaries=tuple(str(p.resolve(strict=True)) for p in (a.baseline,a.candidate))
    expected=a.expected.read_bytes()
    pairs=[]
    with tempfile.TemporaryDirectory(prefix="carrot-runtime-paired-") as tmp:
        work=Path(tmp)
        for binary in binaries:
            one(binary,expected,work)
        for i in range(a.rounds):
            order=(0,1) if i%2==0 else (1,0)
            rows={j:one(binaries[j],expected,work) for j in order}
            pairs.append({"baseline":rows[0],"candidate":rows[1],"order":order})
    summary={}
    for metric in ("wall_ms","cpu_ms","max_rss_kib"):
        before=[p["baseline"][metric] for p in pairs]
        after=[p["candidate"][metric] for p in pairs]
        deltas=[100*(y-x)/x for x,y in zip(before,after,strict=True) if x>0]
        summary[metric]={
            "baseline_median":statistics.median(before),
            "candidate_median":statistics.median(after),
            "paired_delta_pct_median":statistics.median(deltas) if deltas else None,
            "paired_delta_pct_range":[min(deltas),max(deltas)] if deltas else None,
        }
    with a.output.open("x") as out:
        json.dump({"binaries":binaries,"pairs":pairs,"summary":summary},out,indent=2)
    print(json.dumps(summary,indent=2))

if __name__=="__main__":
    main()
