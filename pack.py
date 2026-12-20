import gzip,shutil,pathlib,hashlib
base=pathlib.Path(__file__).resolve().parent
out=base/'bundle'
out.mkdir(exist_ok=True)
for name in ['horizon-client.exe','horizon-prepare.exe']:
 p=base/'target'/'fast'/name
 with p.open('rb') as src,gzip.open(out/(name+'.gz'),'wb',compresslevel=5) as dest: shutil.copyfileobj(src,dest,1024*1024)
 with p.open('rb') as src: (out/(name+'.sha')).write_text(hashlib.file_digest(src,'sha256').hexdigest())
