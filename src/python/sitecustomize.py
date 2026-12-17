# Packages that need a moment's setting up (.pth files) get it here, because they aren't in Python's own folder.
import os, site
e = os.environ.get('WISP_ENV')
if e: site.addsitedir(e)
