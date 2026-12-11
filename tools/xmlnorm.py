"""XML trace normalization shared by tools/xmlcmp.py and tools/sml/smlcmp.py."""
import os, re
import xml.etree.ElementTree as ET
SETTAG = ('adding_wme', 'removing_wme', 'preference')
def norm(msgs):
    """Each message as its top-level elements; adding_wme, removing_wme and preference elements
    compared as sets within each run of them, and their timetags apart from them (as runcmp
    compares the text trace's working-memory and preference lines, John 2026-12-09)."""
    out = []
    if os.environ.get('IDNORM'):
        # identifiers blanked (smem retrieval order, John 2026-12-09), as runcmp's IDNORM
        msgs = [re.sub(r'="[A-Z]\d+"', '="#"', m) for m in msgs]
    # timetags named by the element they were given to (runcmp's ttmap, John 2026-12-10)
    names, seen = {}, {}
    def rename(e):
        for w in e.iter('wme'):
            if 'tag' in w.attrib and w.attrib['tag'] in names: w.attrib['tag'] = names[w.attrib['tag']]
    for m in msgs:
        try:
            kids = list(ET.fromstring(m.replace('\\n', '&#10;')))
        except ET.ParseError:
            out.append(m); continue
        for k in kids:
            if k.tag == 'adding_wme':
                for w in k.iter('wme'):
                    t = w.attrib.get('tag')
                    a = dict(w.attrib); a.pop('tag', None)
                    b = repr(sorted(a.items()))
                    seen[b] = seen.get(b, 0) + 1
                    names[t] = '%s#%d' % (b, seen[b])
            else:
                rename(k)
        i = 0
        while i < len(kids):
            j = i
            while j < len(kids) and kids[j].tag in SETTAG: j += 1
            if j == i:
                out.append(ET.tostring(kids[i], encoding='unicode')); i += 1; continue
            body, tags = [], []
            for k in kids[i:j]:
                rename(k)
                for w in k.iter('wme'):
                    if 'tag' in w.attrib: tags.append(k.tag + w.attrib.pop('tag'))
                body.append(ET.tostring(k, encoding='unicode'))
            out.extend(sorted(body) + sorted(tags))
            i = j
        out.append('--- end of message')
    return out
