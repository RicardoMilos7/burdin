#!/bin/bash
# Temporary diagnostics: why a Cranelift panic program ends with SIGKILL on Apple Silicon.
sw_vers; uname -a
cargo build --profile ci --locked -p carrot_driver --features cranelift 2>&1 | tail -2
C=$PWD/target/ci/carrot
W=$(mktemp -d); cd "$W" || exit 1
printf 'fn main() {\n    print("flush before panic")\n    panic("explicit native panic")\n}\n' > explicit.ct
printf 'fn main() {\n    let data: [u64; 3] = [7, 8, 9]\n    let negative: i64 = -1\n    let index: usize = negative as usize\n    print("flush before panic")\n    let item = data[index]\n    if item == 9 { println("unexpected in-range result") }\n}\n' > bounds.ct
run() { # label exe
  "$2" >out.txt 2>err.txt; echo "[$1] status $? stdout=$(cat out.txt)"; sed 's/^/    err| /' err.txt; }
for p in explicit bounds; do
  "$C" build --backend llvm --offline $p.ct -o $p-llvm
  CARROT_CRANELIFT_RUNTIME_EXPERIMENT=1 "$C" build --backend cranelift --offline $p.ct -o $p-clif
  for i in 1 2 3; do run "$p llvm $i" ./$p-llvm; run "$p clif $i" ./$p-clif; done
  echo "== codesign"; codesign -dvvv ./$p-clif 2>&1; codesign --verify -vvv ./$p-clif 2>&1
  cp $p-clif $p-resigned; codesign -f -s - $p-resigned; run "$p clif resigned" ./$p-resigned
  echo "== load commands"; otool -l $p-clif | grep -A6 "LC_BUILD_VERSION\|LC_UUID\|LC_MAIN"
  echo "== lldb"
  lldb -b -o run -k 'bt' -k 'register read' -k 'disassemble -c 12' -k 'quit' -o bt -o 'register read' -- ./$p-clif 2>&1 | head -150
done
echo "== disassembly"; otool -tvV explicit-clif | head -400
echo "== same path, rebuilt, as the test does"
for p in explicit bounds explicit bounds; do
  for b in llvm cranelift; do
    if [ $b = cranelift ]; then export CARROT_CRANELIFT_RUNTIME_EXPERIMENT=1; else unset CARROT_CRANELIFT_RUNTIME_EXPERIMENT; fi
    "$C" build --backend $b --offline $p.ct -o same-$b; run "same-path $p $b" ./same-$b
  done
done
sleep 10
echo "== crash reports"
for f in $(ls -t ~/Library/Logs/DiagnosticReports/*.ips /Library/Logs/DiagnosticReports/*.ips 2>/dev/null | head -40); do
  case $f in *clif*|*cranelift*) echo "--- $f"; head -c 5000 "$f"; echo;; *) echo "$f";; esac
done
echo "== kernel log"
log show --last 10m --style compact --predicate 'sender == "kernel" OR sender == "AppleMobileFileIntegrity" OR process == "amfid"' 2>/dev/null | grep -i "clif\|cranelift\|sigkill\|codesign\|CODE SIGN\|PAC\|pointer auth" | tail -80
