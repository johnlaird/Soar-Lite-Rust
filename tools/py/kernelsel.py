"""Pick the kernel a driver runs on: KERNEL=soar (Soar 9.6.6's Python SML; needs SOAR966)
or KERNEL=rust (soarlite.sml; build it with tools/build_py.sh). Drivers import `sml` from here.
SML_PORT=N (with KERNEL=soar) makes Soar 9.6.6's Python client connect to a kernel listening
on that port (`CreateRemoteConnection`): a Soar 9.6.6 kernel or the soar-sml server."""
import os, sys
HERE = os.path.dirname(os.path.abspath(__file__))
if os.environ.get('KERNEL', 'rust') == 'soar':
    sys.path.insert(0, os.environ['SOAR966'])
    import Python_sml_ClientInterface as sml
else:
    sys.path.insert(0, os.path.join(HERE, '..', '..', 'python'))
    import soarlite.sml as sml

def kernel():
    """The kernel: in this process, or remote when SML_PORT is set."""
    port = os.environ.get('SML_PORT')
    if port:
        k = sml.Kernel.CreateRemoteConnection(True, '127.0.0.1', int(port))
        if k.HadError():
            sys.exit('connect: ' + k.GetLastErrorDescription())
        return k
    return sml.Kernel.CreateKernelInCurrentThread(True, 0)

def finish(k, agent):
    """Remote: destroy the agent so the kernel is clean for the next run, then disconnect."""
    if os.environ.get('SML_PORT'):
        k.DestroyAgent(agent)
    k.Shutdown()
