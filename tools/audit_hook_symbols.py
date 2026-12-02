"""Reject Skyline hook exports that collide with the game's native SDK symbols."""
import argparse,json,re,struct
from pathlib import Path

def hook_names(source):
 return set(re.findall(r'#\[skyline::hook\([^]]*\)\]\s*(?:pub\s+)?(?:unsafe\s+)?fn\s+(\w+)',source))

def defined_symbols(path):
 b=path.read_bytes()
 if b[:6]!=b'\x7fELF\x02\x01':raise ValueError('Expected ELF64 little endian')
 table=struct.unpack_from('<Q',b,40)[0];width,count=struct.unpack_from('<HH',b,58)
 sections=[struct.unpack_from('<IIQQQQIIQQ',b,table+i*width) for i in range(count)]
 names=set()
 for s in sections:
  if s[1]!=11:continue
  st=sections[s[6]];strings=b[st[4]:st[4]+st[5]]
  for at in range(s[4],s[4]+s[5],s[9]):
   name,info,other,index,value,size=struct.unpack_from('<IBBHQQ',b,at)
   if name and index:names.add(strings[name:strings.index(0,name)].decode('utf-8'))
 return names

def main():
 p=argparse.ArgumentParser(description=__doc__);p.add_argument('elf',type=Path);p.add_argument('--source',type=Path,default=Path('engage-client/src'));p.add_argument('--output',type=Path,required=True);args=p.parse_args()
 from audit_sdk_crypto_runtime import inspect
 files=list(args.source.glob('*.rs')) if args.source.is_dir() else [args.source]
 hooks=set().union(*(hook_names(f.read_text(encoding='utf-8-sig')) for f in files))
 if not hooks:raise ValueError('No hook declarations found')
 sdk=set(inspect(Path(__file__).resolve().parents[1]/'.tools/program-inspection/exefs/sdk',True)['exported_names'])
 defined=defined_symbols(args.elf);collisions=sorted(hooks & defined & sdk)
 report=dict(passed=not collisions,hook_count=len(hooks),defined_hooks=sorted(hooks & defined),sdk_collisions=collisions,elf=str(args.elf))
 args.output.write_text(json.dumps(report,indent=2)+'\n',encoding='utf-8')
 print('Hook/SDK symbol collisions:',collisions)
 raise SystemExit(bool(collisions))
if __name__=='__main__':main()
