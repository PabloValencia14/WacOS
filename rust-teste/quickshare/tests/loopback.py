import pathlib,subprocess,tempfile,threading,queue,json,socket,time
temp=tempfile.TemporaryDirectory(prefix="WacOS-Transfer-")
root=pathlib.Path(temp.name)
f=root/"sample file.txt"; f.write_bytes(b"Quick Share verification"*8192)
q=queue.Queue(); children=[]
def reader(p,i):
 for line in p.stdout:
  try:q.put((i,json.loads(line)))
  except:pass
def cmd(i,**v):
 children[i].stdin.write(json.dumps(v)+"\n");children[i].stdin.flush()
try:
 for i in [0,1]:
  with socket.socket() as s:s.bind(("127.0.0.1",0)); port=s.getsockname()[1]
  p=subprocess.Popen([str(pathlib.Path("target/debug/WacOSQuickShare.exe").resolve()),str(root/str(i)),str(port)],creationflags=getattr(subprocess,"CREATE_NO_WINDOW",0),stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,encoding="utf-8")
  children.append(p); threading.Thread(target=reader,args=(p,i),daemon=True).start()
  while q.get(timeout=8)[1]["event"]!="ready":pass
 def transfer(**payload):
  cmd(0,cmd="send",id="127.0.0.1:"+str(port),**payload)
  accepted=False
  done=set()
  deadline=time.monotonic()+15
  while len(done)<2:
   i,v=q.get(timeout=max(0,deadline-time.monotonic()))
   if v.get("event")!="state":continue
   if i==1 and v["state"]=="WaitingForUserConsent":
    assert not v.get("received")
    cmd(i,cmd="accept",id=v["id"])
    accepted=True
   if v["state"]=="Finished":
    assert accepted
    if i==1:assert v.get("received")==payload.get("text")
    done.add(i)
 transfer(paths=[str(f)])
 assert (root/"1"/f.name).read_bytes()==f.read_bytes()
 transfer(text="Prueba WacOS · 1234\nSecond line")
 print("VERIFIED FILE AND TEXT")
finally:
 for i,p in enumerate(children):
  if p.poll() is None:
   cmd(i,cmd="quit");p.wait(timeout=6)
 temp.cleanup()
