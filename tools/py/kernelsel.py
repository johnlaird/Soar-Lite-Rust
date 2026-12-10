"""Pick the kernel a driver runs on: KERNEL=soar (Soar 9.6.6's Python SML; needs SOAR966)
or KERNEL=rust (soarlite.sml; build it with tools/build_py.sh). Drivers import `sml` from here."""
import os, sys
HERE = os.path.dirname(os.path.abspath(__file__))
if os.environ.get('KERNEL', 'rust') == 'soar':
    sys.path.insert(0, os.environ['SOAR966'])
    import Python_sml_ClientInterface as sml
else:
    sys.path.insert(0, os.path.join(HERE, '..', '..', 'python'))
    import soarlite.sml as sml
