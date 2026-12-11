import sys,os,json
mode=sys.argv[1]
if mode=='soar':
    sys.path.insert(0, os.path.join(os.environ['CMCSOAR'],'tools'))
    import soarsel
    import soar_sml as sml
elif mode=='remote':
    sys.path.insert(0, os.path.join(os.environ['CMCSOAR'],'tools'))
    import soarsel
    import soar_sml as sml
else:
    sys.path.insert(0, os.environ['RUST_PY'])
    import soarlite.sml as sml
if mode=='remote':
    k=sml.Kernel.CreateRemoteConnection(True,'127.0.0.1',int(os.environ['SML_PORT']))
else:
    k=sml.Kernel.CreateKernelInCurrentThread(True,0)
a=k.CreateAgent('q') if mode!='remote' else k.GetAgentByIndex(0)
out=[]
Q="obj-info ball\nlist-all-objs\nobjs-with-flag color green\nbad stuff\n\nobj-info\nobj-info nothere\nobjs-with-flag x\nobj-info box\nobjs-with-flag object-source belief"
out.append(a.SVSQuery(Q))
for c in ['svs --enable','svs S1.scene.sgel add ball world b 0.8 p 0.5 0 0 r 0 0.4 1.1',
          'svs S1.scene.sgel add box world v -1 -1 -1 1 1 1 p 1 0.3 0 s 0.5 0.5 0.5',
          'svs S1.scene.sgel tag add box object-source belief','svs S1.scene.sgel tag add ball color green',
          'svs S1.scene.sgel add g world p 1.5 2.25 1e-7']:
    a.ExecuteCommandLine(c)
out.append(a.SVSQuery(Q))
out.append(a.SVSQuery("obj-info g"))
a.SendSVSInput("a late world b 1 p 3 3 3")
a.RunSelf(1)
out.append(a.SVSQuery("list-all-objs\nobj-info late"))
a.ExecuteCommandLine('svs --disable')
out.append(a.SVSQuery("list-all-objs"))
print(json.dumps(out))
