"""The same metrics, logs and traces to both stacks, by OTLP/JSON to the Collector of compose.yaml (tests/stacks.rs), or of the port given."""
import json,time,urllib.request,random,math,sys
from concurrent.futures import ThreadPoolExecutor
U=f"http://127.0.0.1:{sys.argv[1] if len(sys.argv)>1 else 57318}/v1/"; R=random.Random(7); now=int(time.time()); base=now-1800
def post(sig,b):
    r=urllib.request.Request(U+sig,json.dumps(b).encode(),{'content-type':'application/json'}); urllib.request.urlopen(r,timeout=20).read()
def at(k,v): return {'key':k,'value':{'intValue':str(v)} if isinstance(v,int) else {'stringValue':v}}
def res(svc,host): return {'attributes':[at('service.name',svc),at('service.namespace','shop'),at('deployment.environment.name','test'),at('host.name',host)]}
def pt(t,v,**a): return {'timeUnixNano':str(t*10**9),'startTimeUnixNano':str(base*10**9),'asDouble':v,'attributes':[at(k.replace('__','.'),x) for k,x in a.items()]}
def S(n,u,p): return {'name':n,'unit':u,'sum':{'aggregationTemporality':2,'isMonotonic':True,'dataPoints':p}}
def G(n,u,p): return {'name':n,'unit':u,'gauge':{'dataPoints':p}}
def H(n,t,i,codes):
    out=[]
    for code,k in codes:
        c=[i*k*5,i*k*3,i*k*2,i*k,i*k//4]
        out.append({'timeUnixNano':str(t*10**9),'startTimeUnixNano':str(base*10**9),'explicitBounds':[0.01,0.1,0.5,2.0],'bucketCounts':[str(x) for x in c],'count':str(sum(c)),'sum':i*k*1.7,'attributes':[at('http.response.status_code',code),at('http.route','/orders')]})
    return {'name':n,'unit':'s','histogram':{'aggregationTemporality':2,'dataPoints':out}}
for i in range(121):
    t=base+i*15; rm=[]
    for j,svc in enumerate(['api','catalog','api-v2']):
        m=[G('up','',[pt(t,1.0)]),
           S('process.cpu.time','s',[pt(t,i*(1.7+j),cpu__mode='user'),pt(t,i*.4,cpu__mode='system')]),
           G('process.memory.usage','By',[pt(t,1e8+i*1e5*(j+1))]),
           H('http.server.request.duration',t,i,[(200,7+j),(404,2),(500,1),(503,3)]),
           S('container.cpu.usage.total','ns',[pt(t,i*3e9,container__id='a'),pt(t,i*2e9,container__id='b')]),
           G('container.memory.usage.total','By',[pt(t,2e8+i*1e4,container__id='a'),pt(t,1e8,container__id='b')]),
           S('container.network.io.usage.rx_bytes','By',[pt(t,i*1500.,container__id=c,interface='eth0') for c in 'ab']),
           S('container.network.io.usage.tx_bytes','By',[pt(t,i*700.,container__id=c,interface='eth0') for c in 'ab']),
           S('container.network.io.usage.rx_dropped','{packets}',[pt(t,i*3.,container__id='a',interface='eth0')]),
           S('container.blockio.io_service_bytes_recursive','By',[pt(t,i*4096.*k,container__id='a',operation=o) for k,o in ((1,'read'),(2,'write'))])]
        rm.append({'resource':res(svc,'h1'),'scopeMetrics':[{'metrics':m}]})
    w=math.sin(i/9)
    h=[G('system.cpu.utilization','1',[pt(t,(.6+.2*w) if s=='idle' else .1,cpu=c,state=s) for c in ('cpu0','cpu1') for s in ('idle','user','system')]),
       *[G('system.cpu.load_average.'+k,'{thread}',[pt(t,d+w)]) for k,d in (('1m',2.),('5m',1.5),('15m',1.2))],
       G('system.memory.usage','By',[pt(t,v,state=s) for s,v in (('used',1e9+i*1e6),('free',5e9-i*1e6),('cached',2e9),('buffered',1e8),('slab_reclaimable',3e7))]),
       G('system.memory.utilization','1',[pt(t,.3+i/1000,state='used'),pt(t,.6,state='free')]),
       G('system.paging.usage','By',[pt(t,1e8,state='used',device='s1'),pt(t,3e8,state='free',device='s1'),pt(t,5e7,state='used',device='s2')]),
       S('system.disk.io','By',[pt(t,i*1e5*k,device=d,direction=o) for d in ('sda','sdb') for k,o in ((1,'read'),(3,'write'))]),
       G('system.filesystem.utilization','1',[pt(t,v,mountpoint=m,device=d) for m,v,d in (('/',.4,'a'),('/data',.7+i/1000,'b'),('/',.35,'c'))]),
       S('system.network.io','By',[pt(t,i*1e4*k,device=d,direction=o) for d in ('eth0','wlan0','lo','veth12','br-9','docker0') for k,o in ((1,'transmit'),(2,'receive'))])]
    rm.append({'resource':{'attributes':[at('host.name','h1')]},'scopeMetrics':[{'metrics':h}]})
    post('metrics',{'resourceMetrics':rm})
# logs
T=['GET /orders 200','timeout (5s) at db','say "hi" \\ there','a.b+c [x]','Timeout again','ñandú 100%','`tick` {{x}}','two\nlines']
SEV=[('INFO',9),('WARN',13),('ERROR',17)]
def tid(i): return f'{now:08x}{i:024x}'
for svc in ('api','catalog'):
    recs=[]
    for i in range(300):
        s,n=SEV[i%7%3]; r={'timeUnixNano':str((now-1700)*10**9+i*5_500_000_000+i),'severityText':s,'severityNumber':n,'body':{'stringValue':f'{T[i%8]} #{i:03}'},'attributes':[at('http.route',f'/r{i%3}')]}
        if i%2: r['traceId']=tid(i%40); r['spanId']=f'{i+1:016x}'
        recs.append(r)
    post('logs',{'resourceLogs':[{'resource':res(svc,'h1'),'scopeLogs':[{'logRecords':recs}]}]})
# traces: within last 110 s (Tempo's slack)
tb=(now-100)*10**9
def tr(i):
    st=tb+i*2_300_000_000
    def sp(n,name,par,dur,kind,err): return {'traceId':tid(i),'spanId':f'{i*1000+n:016x}','parentSpanId':'' if not par else f'{i*1000+par:016x}','name':name,'kind':kind,'startTimeUnixNano':str(st+n*10000),'endTimeUnixNano':str(st+n*10000+dur),'attributes':[at('http.response.status_code',500 if err else 200),at('http.route','/orders')],'status':{'code':2,'message':'boom "x"'} if err else {}}
    root='GET /health' if i%5==0 else ('GET /orders.a' if i%2 else 'POST /cart')
    a=[sp(1,root,0,300_000+i*7_000_000,2,i%7==3)]
    k=130 if i==11 else 4
    c=[sp(n,f'SELECT {n%3}',1,n*1500+200_000,3,i%7==3 and n==2) for n in range(2,2+k)]
    post('traces',{'resourceSpans':[{'resource':res('api' if i%4 else 'catalog','h1'),'scopeSpans':[{'spans':a}]},{'resource':res('db','h1'),'scopeSpans':[{'spans':c}]}]})
for i in range(40): tr(i)
print('now',now)
