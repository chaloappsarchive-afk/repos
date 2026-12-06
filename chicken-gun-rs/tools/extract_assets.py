#!/usr/bin/env python3
"""OpenCG -> Rust port asset extractor.

Parses Unity YAML assets (scenes, prefabs, meshes, materials) from the
Chicken Gun (OpenCG) Unity project and produces:

  - models/*.cgm            binary mesh buckets (world-baked static geometry)
  - models/parts/*.cgm      chicken / weapon / prop part meshes (local space)
  - textures/*.qoi          textures converted to QOI (RGBA8)
  - sounds/*.ogg            audio clips (copied)
  - scene/<map>.json        buckets, materials, colliders, spawns, fog
  - chicken.json            Rudy chicken rig
  - weapons.json            view models + weapon stats
  - manifest.json           texture sizes / general metadata

Usage: python3 extract_assets.py <unity_root> <out_dir> [map]
Unity YAML subset parser: no external deps. QOI encoder: stdlib only.
"""
import base64, json, math, os, re, struct, subprocess, shutil, sys
from array import array

# ---------------------------------------------------------------- YAML subset

DOC_RE = re.compile(r'^--- !u!(\d+) &(\d+)\s*$', re.M)

class Doc:
    __slots__ = ('cls', 'fid', 'data', 'name')
    def __init__(self, cls, fid):
        self.cls, self.fid, self.data, self.name = cls, fid, {}, None

def _scalar(s):
    s = s.strip()
    if s == '' or s == 'null' or s == '{}': return None
    if s.startswith('{') and s.endswith('}'):
        d = {}
        body = s[1:-1]
        # split on commas not inside brackets (Unity inline dicts are flat)
        if body.strip():
            for part in _split_top(body):
                if ':' in part:
                    k, v = part.split(':', 1)
                    d[k.strip()] = _scalar(v)
        return d
    if s.startswith('[') and s.endswith(']'):
        body = s[1:-1].strip()
        if not body: return []
        return [_scalar(x) for x in _split_top(body)]
    if len(s) >= 2 and s[0] == s[-1] and s[0] in '"\'':
        return s[1:-1]
    try:
        if re.match(r'^-?\d+$', s) and not (len(s) > 1 and s.lstrip('-')[0] == '0'):
            return int(s)
        if re.match(r'^-?\d*\.\d+(e[+-]?\d+)?$', s, re.I): return float(s)
        if s in ('true', 'True'): return 1
        if s in ('false', 'False'): return 0
    except ValueError:
        pass
    return s

def _split_top(s):
    out, depth, cur, q = [], 0, '', None
    for ch in s:
        if q:
            cur += ch
            if ch == q: q = None
            continue
        if ch in '"\'':
            q = ch; cur += ch; continue
        if ch in '[{': depth += 1
        if ch in ']}': depth -= 1
        if ch == ',' and depth == 0:
            out.append(cur); cur = ''
        else:
            cur += ch
    if cur.strip(): out.append(cur)
    return out

def _indent_of(ln):
    return len(ln) - len(ln.lstrip())

def _parse_block(lines, i, indent):
    """Parse mapping/list block starting at lines[i] with given indent.
    Returns (obj, next_i)."""
    first = lines[i]
    stripped = first.strip()
    if stripped.startswith('- ') or stripped == '-':
        lst = []
        while i < len(lines):
            ln = lines[i]
            if not ln.strip():
                i += 1; continue
            ind = _indent_of(ln)
            if ind < indent: break
            if ind > indent: i += 1; continue
            s = ln.strip()
            if s == '-':
                j = i + 1
                while j < len(lines) and not lines[j].strip(): j += 1
                if j >= len(lines) or _indent_of(lines[j]) <= indent:
                    lst.append(None); i = j; continue
                val, i = _parse_block(lines, j, _indent_of(lines[j]))
                lst.append(val)
            elif s.startswith('- '):
                item = s[2:]
                if item.startswith('{') or item.startswith('['):
                    lst.append(_scalar(item)); i += 1
                elif ':' in item:
                    # unfold '- key: val' + deeper continuation lines into a mapping
                    lines[i] = ' ' * (indent + 2) + item
                    sub, i = _parse_block(lines, i, indent + 2)
                    lst.append(sub)
                else:
                    lst.append(_scalar(item)); i += 1
            else:
                break
        return lst, i
    # mapping
    mp = {}
    while i < len(lines):
        ln = lines[i]
        if not ln.strip():
            i += 1; continue
        ind = _indent_of(ln)
        if ind < indent: break
        if ind > indent: i += 1; continue
        key, rest = _split_key(ln)
        if rest == '__block__':
            j = i + 1
            while j < len(lines) and not lines[j].strip(): j += 1
            if j >= len(lines):
                mp[key] = None
                i = j
                continue
            cj = _indent_of(lines[j])
            s = lines[j].strip()
            if cj <= indent and (s.startswith('- ') or s == '-'):
                val, i = _parse_block(lines, j, cj)
                mp[key] = val
                continue
            if cj <= indent:
                mp[key] = None
                i = j
                continue
            val, i = _parse_block(lines, j, cj)
            mp[key] = val
        else:
            mp[key] = rest
            i += 1
    return mp, i

def _split_key(ln):
    s = ln.strip()
    k, rest = s.split(':', 1)
    rest = rest.strip()
    if rest == '' or rest == '|' or rest == '>':
        rest = '__block__'
    else:
        rest = _scalar(rest)
    return k.strip(), rest

CLASS_NAMES = {1: 'GameObject', 2: 'Component', 4: 'Transform', 21: 'Material', 23: 'MeshRenderer',
               33: 'MeshFilter', 43: 'Mesh', 64: 'MeshCollider', 65: 'BoxCollider', 82: 'AudioSource',
               95: 'Animator', 108: 'Light', 114: 'MonoBehaviour', 135: 'SphereCollider',
               136: 'CapsuleCollider', 137: 'SkinnedMeshRenderer', 157: 'LightmapSettings',
               104: 'RenderSettings', 1001: 'Prefab', 1002: 'EditorExtensionImpl', 222: 'AudioListener',
               2802458392867212045: 'EditorExtension', 850595691: 'AudioListener'}


def decode_vertex_data(vd):
    """Unity/AssetRipper _typelessdata may be hex or base64; m_DataSize gives byte length."""
    import base64 as _b64
    raw = vd.get('_typelessdata') or vd.get('m_DataSize') or ''
    if not raw:
        return b''
    s = ''.join(raw.split())
    try:
        expected = int(vd.get('m_DataSize'))
    except Exception:
        expected = None
    if expected is not None and len(s) == expected * 2:
        try:
            return bytes.fromhex(s)
        except Exception:
            pass
    try:
        d = _b64.b64decode(s)
        if expected is None or len(d) == expected:
            return d
    except Exception:
        pass
    # last resort: try hex anyway
    try:
        return bytes.fromhex(s)
    except Exception:
        return b''

def parse_docs(path):
    text = open(path, errors='ignore').read()
    matches = list(DOC_RE.finditer(text))
    docs = {}
    for n, m in enumerate(matches):
        end = matches[n + 1].start() if n + 1 < len(matches) else len(text)
        body = text[m.end():end]
        lines = body.split('\n')
        # drop the '%YAML/%TAG' header lines on first doc
        lines = [l for l in lines if not l.startswith('%')]
        while lines and not lines[0].strip():
            lines.pop(0)
        if not lines: continue
        cls, fid = int(m.group(1)), int(m.group(2))
        doc = Doc(cls, fid)
        obj, _ = _parse_block(lines, 0, 0)
        if isinstance(obj, dict):
            cn = CLASS_NAMES.get(cls)
            if cn and list(obj.keys()) == [cn]:
                obj = obj[cn]
            doc.data = obj
        else:
            doc.data = {}
        docs[fid] = doc
        # remember name for GameObjects
        if isinstance(doc.data.get('m_Name'), str):
            doc.name = doc.data['m_Name']
    return docs

# ---------------------------------------------------------------- quaternion / matrix

def quat_mat(x, y, z, w):
    return [
        1 - 2*(y*y + z*z), 2*(x*y - z*w),   2*(x*z + y*w),   0,
        2*(x*y + z*w),   1 - 2*(x*x + z*z), 2*(y*z - x*w),   0,
        2*(x*z - y*w),   2*(y*z + x*w),     1 - 2*(x*x + y*y), 0,
        0, 0, 0, 1,
    ]

def mat_mul(a, b):
    # column-major 4x4 (Unity): out = a * b
    out = [0.0] * 16
    for c in range(4):
        for r in range(4):
            out[c*4 + r] = sum(a[k*4 + r] * b[c*4 + k] for k in range(4))
    return out

def trs(pos, rot, scale):
    R = quat_mat(*rot)
    for c in range(3):
        for r in range(3):
            R[c*4 + r] *= scale[r]
    R[12], R[13], R[14] = pos
    return R

F_MIRROR = [1,0,0,0,  0,1,0,0,  0,0,-1,0,  0,0,0,1]

def mirror(m):
    """LH->RH: M' = F * M * F."""
    return mat_mul(F_MIRROR, mat_mul(m, F_MIRROR))

def mat_pos(m):
    return (m[12], m[13], m[14])

def xform(m, v):
    x, y, z = v
    w = m[3]*x + m[7]*y + m[11]*z + m[15]
    return (m[0]*x + m[4]*y + m[8]*z + m[12],
            m[1]*x + m[5]*y + m[9]*z + m[13],
            m[2]*x + m[6]*y + m[10]*z + m[14])

def xform_dir(m, v):
    x, y, z = v
    return (m[0]*x + m[4]*y + m[8]*z,
            m[1]*x + m[5]*y + m[9]*z,
            m[2]*x + m[6]*y + m[10]*z)

def mat_inv(m):
    # general 4x4 inverse (cofactor)
    a, b, c, d = m[0], m[4], m[8], m[12]
    e, f, g, h = m[1], m[5], m[9], m[13]
    i, j, k, l = m[2], m[6], m[10], m[14]
    mm, n, o, p = m[3], m[7], m[11], m[15]
    q0 = i*f - j*e; q1 = j*a - i*b; q2 = k*b - l*a; q3 = l*e - k*f
    det = q0*o + q1*n + q2*mm + q3*p
    if abs(det) < 1e-12:
        return None
    return [ (f*p - g*n - h*j)/det, (g*mm - e*p + h*i)/det, (e*n - f*mm - h*o)/det, 0,
             (k*n - j*p - l*i)/det, (a*p - c*mm + l*b)/det, (c*i - a*n - l*o)/det, 0,
             (j*mm - k*n + l*e)/det, (c*b - a*p - l*a)/det, (a*j - c*e + l*d)/det, 0,
             (-(k*o - j*p)*d - (i*p - l*n)*b - (j*o - k*n)*a)/det, 0, 0, 0 ]  # approx col-major? fixed below

# NOTE: hand-rolled inverse is error-prone; use adjugate properly:
def mat_inv(m):
    A = [[m[0], m[4], m[8], m[12]],
         [m[1], m[5], m[9], m[13]],
         [m[2], m[6], m[10], m[14]],
         [m[3], m[7], m[11], m[15]]]  # row-major view
    def minor(r, c):
        return [ [A[i][j] for j in range(4) if j != c] for i in range(4) if i != r ]
    def det3(s):
        return (s[0][0]*(s[1][1]*s[2][2] - s[1][2]*s[2][1])
              - s[0][1]*(s[1][0]*s[2][2] - s[1][2]*s[2][0])
              + s[0][2]*(s[1][0]*s[2][1] - s[1][1]*s[2][0]))
    cof = []
    for r in range(4):
        row = []
        for c in range(4):
            row.append(((-1)**(r+c)) * det3(minor(r, c)))
        cof.append(row)
    det = sum(A[0][c] * cof[0][c] for c in range(4))
    if abs(det) < 1e-12:
        return None
    inv = [ [cof[c][r]/det for c in range(4)] for r in range(4) ]  # adjugate transpose
    out = []
    for c in range(4):
        for r in range(4):
            out.append(inv[r][c])
    return out

# ---------------------------------------------------------------- QOI encoder

QOI_OP_INDEX, QOI_OP_DIFF, QOI_OP_LUMA, QOI_OP_RUN, QOI_OP_RGB, QOI_OP_RGBA = 0, 0x40, 0x80, 0xC0, 0xFE, 0xFF

def qoi_encode(pixels, w, h, channels=4):
    """Minimal QOI encoder. pixels: bytes RGBA/RGB."""
    out = bytearray(b'qoif' + struct.pack('>II', w, h) + bytes([channels, 0]))
    index = [b'\x00\x00\x00\x00'] * 64
    px = bytearray(b'\x00\x00\x00\xff')
    run = 0
    n = w * h
    def dr_dg_db(pr, pg, pb, r, g, b):
        return r - pr, g - pg, b - pb
    i = 0
    pos = 0
    while i < n:
        r = pixels[pos]; g = pixels[pos+1]; b = pixels[pos+2]
        if channels == 4: a = pixels[pos+3]
        else: a = 255
        pos += channels
        i += 1
        if px == bytes([r, g, b, a]):
            run += 1
            if run == 62 or i == n:
                out.append(QOI_OP_RUN | (run - 1)); run = 0
            continue
        if run > 0:
            out.append(QOI_OP_RUN | (run - 1)); run = 0
        hash_pos = ((r*3 + g*5 + b*7 + a*11) % 64)
        if index[hash_pos] == bytes([r, g, b, a]):
            out.append(QOI_OP_INDEX | hash_pos)
            px = bytes([r, g, b, a])  # QOI spec: INDEX sets px to the indexed pixel
        else:
            index[hash_pos] = bytes([r, g, b, a])
            pr, pg, pb, pa = px
            px = bytes([r, g, b, a])
            if channels == 4 and a != pa:
                out += bytes([QOI_OP_RGBA, r, g, b, a]); continue
            dr, dg, db = dr_dg_db(pr, pg, pb, r, g, b)
            if -2 <= dr < 2 and -2 <= dg < 2 and -2 <= db < 2 and not (r == pr and g == pg and b == pb):
                out.append(QOI_OP_DIFF | ((dr+2) << 4) | ((dg+2) << 2) | (db+2))
            elif -32 <= dg < 32 and -7 <= dg - dr < 8 and -7 <= dg - db < 8:
                out.append(QOI_OP_LUMA | (dg + 32))
                out.append(((dr - dg + 8) << 4) | (db - dg + 8))
            else:
                out += bytes([QOI_OP_RGB, r, g, b])
    return bytes(out)

def png_to_qoi(png_path, qoi_path):
    """Decode png -> rgba raw via ImageMagick, then QOI-encode."""
    raw = subprocess.run(['convert', png_path, '-depth', '8', 'rgba:-'],
                         capture_output=True, check=True).stdout
    # read dims from png header (IHDR)
    with open(png_path, 'rb') as f:
        head = f.read(33)
    w = struct.unpack('>I', head[16:20])[0]
    h = struct.unpack('>I', head[20:24])[0]
    bd = head[24]; ct = head[25]
    if len(raw) < w*h*4:
        # palette/gray with alpha converted; ImageMagick rgba:- should give 4ch
        return None
    data = qoi_encode(raw, w, h, 4)
    open(qoi_path, 'wb').write(data)
    return (w, h, len(data))

# ---------------------------------------------------------------- CGM writer

def write_cgm(path, verts, indices, subranges):
    """verts: list of tuples (x,y,z, nx,ny,nz, u,v, r,g,b,a)
       subranges: list of (first, count) into indices."""
    with open(path, 'wb') as f:
        f.write(b'CGM1')
        f.write(struct.pack('<II', len(verts), len(subranges)))
        for v in verts:
            f.write(struct.pack('<8f4B', *v[:8], *(max(0, min(255, int(c*255))) for c in v[8:12])))
        for (first, count) in subranges:
            f.write(struct.pack('<II', first, count))
        f.write(struct.pack('<%dI' % len(indices), *indices))

# ---------------------------------------------------------------- helpers

class Extractor:
    def __init__(self, root, out):
        self.root = root
        self.out = out
        self.guid2path = {}
        self.script_names = {}
        self.models_written = {}     # mesh path -> cgm filename
        self.textures = {}           # guid -> (file, w, h)
        self.sounds = {}             # guid -> copied name
        self.mats_cache = {}         # mat path -> dict
        self._mesh_cache = {}
        os.makedirs(out, exist_ok=True)
        for sub in ('models', 'models/parts', 'textures', 'sounds', 'scene'):
            os.makedirs(os.path.join(out, sub), exist_ok=True)

    def build_guid_map(self):
        for dirpath, dirs, files in os.walk(self.root):
            dirs[:] = [d for d in dirs if d not in ('.git',)]
            for f in files:
                if f.endswith('.meta'):
                    m = re.search(r'^guid: ([0-9a-f]{32})', open(os.path.join(dirpath, f), errors='ignore').read(), re.M)
                    if m:
                        self.guid2path[m.group(1)] = os.path.join(dirpath, f[:-5])
        print('guid map: %d assets' % len(self.guid2path))
        # script guids -> class names
        sdir = os.path.join(self.root, 'Assets', 'Scripts', 'Assembly-CSharp')
        if os.path.isdir(sdir):
            for f in os.listdir(sdir):
                if f.endswith('.cs.meta'):
                    m = re.search(r'^guid: ([0-9a-f]{32})', open(os.path.join(sdir, f), errors='ignore').read(), re.M)
                    if m:
                        self.script_names[m.group(1)] = f[:-8]

    # ---- meshes
    def parse_mesh(self, path):
        if path in self._mesh_cache:
            return self._mesh_cache[path]
        docs = parse_docs(path)
        r = None
        for d in docs.values():
            if 'Mesh' in d.data:
                r = d.data['Mesh']; break
            if 'm_VertexData' in d.data:
                r = d.data; break
        self._mesh_cache[path] = r
        return r

    def mesh_to_cgm(self, mesh_path, out_name, world=None, uv_st=(1, 1, 0, 0), force_color=None, zflip_world=True):
        """Convert a Unity mesh (YAML) to CGM. If world matrix given, bake it (LH->RH)."""
        mesh = self.parse_mesh(mesh_path)
        if mesh is None:
            return None
        vd = mesh.get('m_VertexData') or {}
        count = int(vd.get('m_VertexCount', 0))
        if count == 0:
            return None
        data = decode_vertex_data(vd)
        if not data:
            return None
        stride = int(round(len(data) / count)) if count else 0
        if stride == 0 or abs(len(data) - stride * count) > stride:
            return None
        chans = vd.get('m_Channels') or []
        def ch(slot):
            if slot < len(chans) and int(chans[slot].get('dimension', 0)) > 0:
                return (int(chans[slot]['offset']), int(chans[slot]['dimension']), int(chans[slot].get('format', 0)))
            return None
        p_ch, n_ch, t_ch, c_ch, u_ch = ch(0), ch(1), ch(2), ch(3), ch(4)
        if p_ch is None: return None
        def get(off, dim, fmt, idx):
            base = idx * stride + off
            if fmt == 0:
                return list(struct.unpack_from('<%df' % dim, data, base))
            if fmt == 1:
                return [b / 255.0 for b in data[base:base+dim]]
            if fmt == 2:
                vals = struct.unpack_from('<%dh' % dim, data, base)
                return [max(-1.0, min(1.0, v / 32767.0)) for v in vals]
            return [0.0] * dim
        # indices
        idx_hex = (mesh.get('m_IndexBuffer') or '').strip()
        ib = bytes.fromhex(idx_hex)
        iformat = int(mesh.get('m_IndexFormat', 0))
        iw = 4 if iformat == 1 else 2
        def read_idx(k):
            if iw == 4:
                return struct.unpack_from('<I', ib, k*4)[0]
            return struct.unpack_from('<H', ib, k*2)[0]
        verts = []
        remap = {}
        indices = []
        subranges = []
        for sub in (mesh.get('m_SubMeshes') or []):
            if int(sub.get('topology', 0)) != 0:
                continue
            first_byte = int(sub['firstByte']); ic = int(sub['indexCount'])
            base_v = int(sub.get('baseVertex', 0))
            start = len(indices)
            for k in range(ic):
                vi = read_idx((first_byte // iw) + k) + base_v
                if vi not in remap:
                    remap[vi] = len(verts)
                    p = get(*p_ch, vi)
                    if n_ch: n = get(*n_ch, vi)
                    else: n = [0, 1, 0]
                    if u_ch: uv = get(*u_ch, vi)
                    else: uv = [0, 0]
                    # LH->RH: negate z for positions & normals; flip uv v
                    px, py, pz = p[0], p[1], p[2]
                    nx, ny, nz = n[0], n[1], n[2]
                    if world is not None:
                        pw = xform(world, (px, py, pz))
                        nw = xform_dir(world, (nx, ny, nz))
                        l = math.sqrt(nw[0]**2 + nw[1]**2 + nw[2]**2) or 1.0
                        px, py, pz = pw; nx, ny, nz = (nw[0]/l, nw[1]/l, nw[2]/l)
                    else:
                        px, py, pz = px, py, -pz
                        nx, ny, nz = nx, ny, -nz
                    if max(abs(px), abs(py), abs(pz)) > 1e6:
                        continue
                    u, v = uv[0]*uv_st[0] + uv_st[2], uv[1]*uv_st[1] + uv_st[3]
                    v = 1.0 - v
                    if force_color is not None:
                        col = force_color
                    else:
                        col = (1, 1, 1, 1)
                    verts.append((px, py, pz, nx, ny, nz, u, v, col[0], col[1], col[2], col[3]))
                indices.append(remap[vi])
            subranges.append((start, ic))
        if not verts:
            return None
        write_cgm(out_name, verts, indices, subranges)
        return out_name

    def export_mesh_ref(self, guid, cache_dir, name_hint, world=None, uv_st=(1,1,0,0)):
        """Export a mesh asset (by guid) once; returns cgm path or None."""
        mesh_path = self.guid2path.get(guid)
        if not mesh_path or not mesh_path.endswith('.asset'):
            return None
        key = guid
        if key in self.models_written:
            return self.models_written[key]
        base = re.sub(r'[^A-Za-z0-9_.-]+', '_', name_hint or os.path.basename(mesh_path)[:-6])[:60]
        fn = os.path.join('models', 'm_%s.cgm' % base)
        r = self.mesh_to_cgm(mesh_path, os.path.join(self.out, fn), world=world, uv_st=uv_st)
        self.models_written[key] = fn if r else None
        return self.models_written[key]

    # ---- materials
    def load_material(self, guid_or_path):
        """Returns dict {tex_guid, color(r,g,b,a), st(sx,sy,ox,oy), shader}."""
        path = guid_or_path if os.path.isabs(guid_or_path) else self.guid2path.get(guid_or_path)
        if not path or not path.endswith('.mat'):
            return None
        if path in self.mats_cache:
            return self.mats_cache[path]
        docs = parse_docs(path)
        mat = None
        for d in docs.values():
            if 'Material' in d.data:
                mat = d.data['Material']; break
            if 'm_SavedProperties' in d.data:
                mat = d.data; break
        if mat is None:
            return None
        out = {'tex': None, 'color': (1, 1, 1, 1), 'st': (1, 1, 0, 0), 'shader': ''}
        sp = mat.get('m_SavedProperties') or {}

        def norm_map(x):
            """Unity may serialize maps as dict {name: val} or list [{first: name, second: val}]."""
            if isinstance(x, list):
                out = {}
                for e in x:
                    if isinstance(e, dict) and 'first' in e:
                        out[e['first']] = e.get('second') or {}
                return out
            return x if isinstance(x, dict) else {}

        texs = norm_map(sp.get('m_TexEnvs'))
        mt = texs.get('_MainTex') or {}
        tv = (mt.get('m_Texture') or {})
        if isinstance(tv, dict) and tv.get('guid'):
            out['tex'] = tv['guid']
        cols = norm_map(sp.get('m_Colors'))
        c = cols.get('_Color') or {}
        if isinstance(c, dict):
            try:
                out['color'] = (float(c.get('r', 1)), float(c.get('g', 1)), float(c.get('b', 1)), float(c.get('a', 1)))
            except Exception:
                pass
        st = (mt.get('m_Scale') or {}); of = (mt.get('m_Offset') or {})
        try:
            out['st'] = (float(st.get('x', 1)), float(st.get('y', 1)), float(of.get('x', 0)), float(of.get('y', 0)))
        except Exception:
            pass
        sh = (mat.get('m_Shader') or {})
        if isinstance(sh, dict) and sh.get('guid'):
            sp2 = self.guid2path.get(sh['guid'])
            if sp2 and sp2.endswith('.shader'):
                out['shader'] = os.path.basename(sp2)[:-7]
            elif sp2 and sp2.endswith(('.cs',)):
                out['shader'] = ''
        self.mats_cache[path] = out
        return out

    def export_texture(self, guid):
        if guid in self.textures:
            return self.textures[guid]
        p = self.guid2path.get(guid)
        if not p or not p.lower().endswith(('.png', '.jpg', '.jpeg', '.tga')):
            return None
        base = re.sub(r'[^A-Za-z0-9_.-]+', '_', os.path.basename(p))[:60]
        qoi = os.path.join('textures', base + '.qoi')
        try:
            r = png_to_qoi(p, os.path.join(self.out, qoi))
        except Exception as e:
            print('  tex fail %s: %s' % (base, e))
            r = None
        self.textures[guid] = (qoi, r[0], r[1]) if r else None
        return self.textures[guid]

    def export_sound(self, guid, name):
        if guid in self.sounds:
            return self.sounds[guid]
        p = self.guid2path.get(guid)
        if not p or not p.lower().endswith(('.ogg', '.wav')):
            return None
        base = re.sub(r'[^A-Za-z0-9_.-]+', '_', name)[:50] + os.path.splitext(p)[1].lower()
        dst = os.path.join('sounds', base)
        shutil.copyfile(p, os.path.join(self.out, dst))
        self.sounds[guid] = dst
        return dst

# ---------------------------------------------------------------- scene export

def export_scene(ex, scene_path, map_name):
    print('== scene %s' % map_name, flush=True)
    docs = parse_docs(scene_path)
    gos = {fid: d for fid, d in docs.items() if d.cls == 1}
    trans = {fid: d for fid, d in docs.items() if d.cls == 4}
    filters = {fid: d for fid, d in docs.items() if d.cls == 33}
    renderers = {fid: d for fid, d in docs.items() if d.cls == 23}
    colliders = {fid: d for fid, d in docs.items() if d.cls == 64}  # MeshCollider
    # component lookup per GameObject
    comp = {}
    for fid, d in docs.items():
        pass
    for go in gos.values():
        for c in (go.data.get('m_Component') or []):
            cf = c.get('component', {}).get('fileID') if isinstance(c, dict) else None
            if cf:
                comp.setdefault(go.fid, []).append(cf)
    go_transform = {}
    for gofid, comps in comp.items():
        for cf in comps:
            d = docs.get(cf)
            if d and d.cls == 4:
                go_transform[gofid] = cf
    # transform hierarchy -> world matrices
    def local_matrix(tf_data):
        T = tf_data.get('Transform', tf_data)
        lp = T.get('m_LocalPosition') or {}
        lr = T.get('m_LocalRotation') or {}
        ls = T.get('m_LocalScale') or {}
        try:
            p = (float(lp.get('x', 0)), float(lp.get('y', 0)), float(lp.get('z', 0)))
            r = (float(lr.get('x', 0)), float(lr.get('y', 0)), float(lr.get('z', 0)), float(lr.get('w', 1)))
            s = (float(ls.get('x', 1)), float(ls.get('y', 1)), float(ls.get('z', 1)))
        except Exception:
            p, r, s = (0, 0, 0), (0, 0, 0, 1), (1, 1, 1)
        return trs(p, r, s)
    world_cache = {}
    def world_matrix(tfid):
        if tfid in world_cache:
            return world_cache[tfid]
        d = docs.get(tfid)
        if d is None or d.cls != 4:
            return trs((0, 0, 0), (0, 0, 0, 1), (1, 1, 1))
        L = local_matrix(d.data)
        fat = ((d.data.get('Transform') or d.data).get('m_Father') or {}).get('fileID', 0)
        W = mat_mul(world_matrix(fat), L) if fat else L
        world_cache[tfid] = W
        return W
    def go_active_chain(gofid):
        go = gos.get(gofid)
        if go is None: return False
        if int(go.data.get('m_IsActive', 1)) == 0: return False
        t = go_transform.get(gofid)
        if not t: return True
        fat = ((docs[t].data.get('Transform') or docs[t].data).get('m_Father') or {}).get('fileID', 0)
        if not fat: return True
        # father transform -> its GameObject
        fd = docs.get(fat)
        if fd is None: return True
        parent_go = (fd.data.get('Transform') or fd.data).get('m_GameObject', {}).get('fileID')
        if not parent_go: return True
        return go_active_chain(parent_go)

    # RenderSettings (fog / ambient)
    fog = {'color': (0.35, 0.35, 0.35), 'end': 300, 'ambient': (0.77, 0.77, 0.69)}
    for d in docs.values():
        if 'RenderSettings' in d.data:
            rs = d.data['RenderSettings']
            fc = rs.get('m_FogColor') or {}
            try: fog['color'] = (float(fc.get('r', .35)), float(fc.get('g', .35)), float(fc.get('b', .35)))
            except Exception: pass
            fog['end'] = float(rs.get('m_LinearFogEnd', 300) or 300)
            ac = rs.get('m_AmbientSkyColor') or {}
            try: fog['ambient'] = (float(ac.get('r', .8)), float(ac.get('g', .8)), float(ac.get('b', .8)))
            except Exception: pass

    # iterate renderers
    buckets = {}      # key -> {'mesh': path, 'verts': [], 'indices': [], 'ranges': []}
    materials = []    # list of {'tex': path|None, 'color': [r,g,b,a]}
    mat_key = {}
    colliders_out = []
    names_out = []
    spawns = []

    def bucket_for(matd):
        tex_qoi = None
        if matd['tex']:
            tr = ex.export_texture(matd['tex'])
            tex_qoi = tr[0] if tr else None
        col = [round(x, 4) for x in matd['color']]
        key = (tex_qoi, tuple(col))
        if key not in mat_key:
            mat_key[key] = len(materials)
            materials.append({'tex': tex_qoi, 'color': col})
        return mat_key[key], matd['st']

    n_obj = 0
    # ---- predecoded mesh cache (decode vertex/idx data once per asset)
    pre_cache = {}
    def predecode(mesh_path, mesh):
        if mesh_path in pre_cache:
            return pre_cache[mesh_path]
        vd = mesh.get('m_VertexData') or {}
        count = int(vd.get('m_VertexCount', 0))
        data = decode_vertex_data(vd)
        if not data:
            pre_cache[mesh_path] = None; return None
        stride = int(round(len(data) / count)) if count else 0
        if not stride or abs(len(data) - stride * count) > stride:
            pre_cache[mesh_path] = None; return None
        chans = vd.get('m_Channels') or []
        def ch(slot):
            if slot < len(chans) and int(chans[slot].get('dimension', 0)) > 0:
                return (int(chans[slot]['offset']), int(chans[slot]['dimension']), int(chans[slot].get('format', 0)))
            return None
        p_ch, n_ch, u_ch = ch(0), ch(1), ch(4)
        if p_ch is None or p_ch[2] != 0:
            pre_cache[mesh_path] = None; return None
        f = array('f')
        f.frombytes(data)
        sf = stride // 4
        ib = bytes.fromhex((mesh.get('m_IndexBuffer') or '').strip())
        iw = 4 if int(mesh.get('m_IndexFormat', 0)) == 1 else 2
        nidx = len(ib) // iw
        if iw == 4:
            idxs = struct.unpack('<%dI' % nidx, ib)
        else:
            idxs = struct.unpack('<%dH' % nidx, ib)
        subs = [s for s in (mesh.get('m_SubMeshes') or []) if int(s.get('topology', 0)) == 0]
        pd = {'f': f, 'sf': sf, 'p_ch': p_ch, 'n_ch': n_ch, 'u_ch': u_ch,
              'idxs': idxs, 'iw': iw, 'subs': subs, 'count': count}
        pre_cache[mesh_path] = pd
        return pd

    baked_seen = set()
    # precollect combined-mesh users: guid -> [(obj_name, obj_pos, mats)]
    combined_users = {}
    def is_combined(mesh):
        aabb = mesh.get('m_LocalAABB') or {}
        e0 = aabb.get('m_Extent') or {}
        try:
            return max(float(e0.get('x', 0)), float(e0.get('y', 0)), float(e0.get('z', 0))) > 30
        except Exception:
            return False
    for gofid, go in sorted(gos.items()):
        nm = go.name or ('go%d' % gofid)
        names_out.append(nm)
        if 'spawn' in nm.lower():
            t = go_transform.get(gofid)
            if t:
                W = world_matrix(t)
                p = mat_pos(W)
                spawns.append([round(p[0], 2), round(p[1], 2), round(p[2], 2)])
        if not go_active_chain(gofid):
            continue
        mf = None; mr = None
        for cf in comp.get(gofid, []):
            d = docs.get(cf)
            if d and d.cls == 33: mf = d
            if d and d.cls == 23: mr = d
        if mf is None or mr is None:
            continue
        mg = ((mf.data.get('MeshFilter') or mf.data).get('m_Mesh') or {})
        mguid = mg.get('guid')
        if not mguid:
            continue
        t = go_transform.get(gofid)
        if t is None: continue
        W = world_matrix(t)
        # materials per submesh
        rdata = (mr.data.get('MeshRenderer') or mr.data)
        mats = []
        for m in (rdata.get('m_Materials') or []):
            g = (m or {}).get('guid')
            matd = ex.load_material(g) if g else None
            mats.append(matd)
        mesh_path = ex.guid2path.get(mguid)
        if not mesh_path:
            continue
        mesh = ex.parse_mesh(mesh_path)
        if mesh is None:
            continue
        pd = predecode(mesh_path, mesh)
        if pd is None:
            continue
        if is_combined(mesh):
            # static-batched world-space mesh: submesh i <-> nearest object by centroid
            Wp = mat_pos(W)
            u = combined_users.setdefault(mguid, {'path': mesh_path, 'pd': pd, 'users': []})
            u['users'].append((Wp, mats))
            continue
        Wm = mirror(W)
        nsub = len(pd['subs'])
        n_obj += 1
        if n_obj % 100 == 0:
            print('  obj %d %s' % (n_obj, go.name), flush=True)
        Wm = mirror(W)
        wkey = tuple(round(x, 4) for x in Wm)
        for si in range(max(1, nsub)):
            matd = mats[si] if si < len(mats) else (mats[0] if mats else None)
            if matd is None:
                matd = {'tex': None, 'color': (1, 1, 1, 1), 'st': (1, 1, 0, 0)}
            mi, st = bucket_for(matd)
            ded = (mguid, si, wkey, mi, tuple(round(x, 4) for x in st))
            if ded in baked_seen:
                continue
            baked_seen.add(ded)
            key = (mguid, si, mi, tuple(round(x, 4) for x in st))
            bake_sub(pd, si, Wm, matd['color'], st, key)

    def bake_sub(pd, si, Wm, col, st, key):
        b = buckets.get(key)
        if b is None:
            b = {'verts': [], 'indices': [], 'ranges': [], 'mat': key[2], 'mesh': key[0]}
            buckets[key] = b
        sub = pd['subs'][si]
        first_byte = int(sub['firstByte']); ic = int(sub['indexCount'])
        base_v = int(sub.get('baseVertex', 0))
        start = len(b['indices'])
        f = pd['f']; sf = pd['sf']
        p_off, n_off, u_off = pd['p_ch'][0] // 4, (pd['n_ch'][0] // 4 if pd['n_ch'] else None), (pd['u_ch'][0] // 4 if pd['u_ch'] else None)
        n_fmt = pd['n_ch'][2] if pd['n_ch'] else 0
        idxs = pd['idxs']
        bverts = b['verts']; binds = b['indices']
        remap = {}
        m0, m1, m2 = Wm[0], Wm[1], Wm[2]
        m4, m5, m6 = Wm[4], Wm[5], Wm[6]
        m8, m9, m10 = Wm[8], Wm[9], Wm[10]
        m12, m13, m14 = Wm[12], Wm[13], Wm[14]
        stx, sty, sox, soy = st
        for k in range(ic):
            vi = idxs[first_byte // pd['iw'] + k] + base_v
            ri = remap.get(vi)
            if ri is None:
                ri = len(bverts)
                remap[vi] = ri
                base = vi * sf
                px = f[base + p_off]; py = f[base + p_off + 1]; pz = f[base + p_off + 2]
                if n_off is not None and n_fmt == 0:
                    nx = f[base + n_off]; ny = f[base + n_off + 1]; nz = f[base + n_off + 2]
                else:
                    nx = ny = 0.0; nz = 1.0
                if u_off is not None:
                    u = f[base + u_off] * stx + sox
                    v = 1.0 - (f[base + u_off + 1] * sty + soy)
                else:
                    u = v = 0.0
                wx = m0*px + m4*py + m8*pz + m12
                wy = m1*px + m5*py + m9*pz + m13
                wz = m2*px + m6*py + m10*pz + m14
                nx2 = m0*nx + m4*ny + m8*nz
                ny2 = m1*nx + m5*ny + m9*nz
                nz2 = m2*nx + m6*ny + m10*nz
                l = math.sqrt(nx2*nx2 + ny2*ny2 + nz2*nz2) or 1.0
                bverts.append((wx, wy, wz, nx2/l, ny2/l, nz2/l, u, v, col[0], col[1], col[2], col[3]))
            binds.append(ri)
        b['ranges'].append((start, ic))

    # bake static-batched (combined, world-space) meshes: submesh i <-> nearest object (2D)
    all_users = [(Wp, ms) for u in combined_users.values() for (Wp, ms) in u['users']]
    for mguid, u in combined_users.items():
        pd = u['pd']; mesh_path = u['path']
        f = pd['f']; sf = pd['sf']
        p_off = pd['p_ch'][0] // 4
        iw = pd['iw']; idxs = pd['idxs']
        nsub = len(pd['subs'])
        users = u['users'] or all_users
        if n_obj % 50 == 0:
            print('  combined %s subs=%d users=%d' % (mesh_path.split('/')[-1][:40], nsub, len(users)), flush=True)
        for si, sub in enumerate(pd['subs']):
            fb = int(sub['firstByte']); ic = int(sub['indexCount']); bv = int(sub.get('baseVertex', 0))
            sx = sz = 0.0; n = 0
            for k in range(0, ic, 3):
                vi = idxs[fb // iw + k] + bv
                base = vi * sf
                sx += f[base + p_off]; sz += f[base + p_off + 2]; n += 1
            mats = None
            if n and users:
                bd = 1e18; best = None
                for (Wp, ms) in users:
                    d2 = (Wp[0]-sx)**2 + (Wp[2]-sz)**2
                    if d2 < bd: bd = d2; best = ms
                if best is not None:
                    mats = best
            if mats is None and all_users:
                mats = all_users[0][1]
            matd = mats[0] if mats else None
            if matd is None:
                matd = {'tex': None, 'color': (1, 1, 1, 1), 'st': (1, 1, 0, 0)}
            if si < 8 and mguid in combined_users and combined_users[mguid]['path'] == u['path']:
                print('    DBG si=%d mats=%s tex=%s color=%s users=%d' % (
                    si, len(mats or []), matd['tex'], matd['color'], len(users)), flush=True)
            mi, st = bucket_for(matd)
            key = (mguid, si, mi, tuple(round(x, 4) for x in st))
            ded = (mguid, si, key[3], mi, key[3])
            if ded in baked_seen:
                continue
            baked_seen.add(ded)
            bake_sub(pd, si, F_MIRROR, matd['color'], st, key)

    # write buckets
    out_buckets = []
    total_v = 0
    bi = 0
    for key, b in buckets.items():
        if not b['verts']: continue
        fn = 'models/scene_%02d.cgm' % bi
        write_cgm(os.path.join(ex.out, fn), b['verts'], b['indices'], b['ranges'])
        out_buckets.append({'mesh': fn, 'mat': b['mat']})
        total_v += len(b['verts'])
        bi += 1
    print('  objects=%d buckets=%d verts=%d' % (n_obj, bi, total_v))

    # colliders
    nc = 0
    for d in colliders.values():
        cd = (d.data.get('MeshCollider') or d.data)
        gofid = (cd.get('m_GameObject') or {}).get('fileID')
        go = gos.get(gofid)
        if go is None or int(go.data.get('m_IsActive', 1)) == 0:
            continue
        mg = (cd.get('m_Mesh') or {})
        mguid = mg.get('guid')
        mesh_path = ex.guid2path.get(mguid)
        if not mesh_path: continue
        mesh = ex.parse_mesh(mesh_path)
        if mesh is None: continue
        aabb = mesh.get('m_LocalAABB') or {}
        c0 = aabb.get('m_Center') or {}; e0 = aabb.get('m_Extent') or {}
        try:
            center = (float(c0.get('x', 0)), float(c0.get('y', 0)), float(c0.get('z', 0)))
            ext = (float(e0.get('x', 0)), float(e0.get('y', 0)), float(e0.get('z', 0)))
        except Exception:
            continue
        if max(ext) <= 0.001 or max(ext) > 500:
            continue
        t = go_transform.get(gofid)
        if t is None: continue
        W = mirror(world_matrix(t))
        inv = mat_inv(W)
        if inv is None: continue
        colliders_out.append({'m': [round(x, 5) for x in inv],   # inverse of world matrix (LH->RH space)
                              'c': [round(x, 3) for x in center],
                              'h': [round(x, 3) for x in ext],
                              'trig': int(cd.get('m_IsTrigger', 0))})
        nc += 1
    print('  colliders=%d' % nc)

    scene = {
        'map': map_name,
        'buckets': out_buckets,
        'materials': materials,
        'colliders': colliders_out,
        'spawns': spawns,
        'fog': fog,
    }
    with open(os.path.join(ex.out, 'scene', '%s.json' % map_name), 'w') as f:
        json.dump(scene, f)
    with open(os.path.join(ex.out, 'scene', '%s_names.json' % map_name), 'w') as f:
        json.dump(names_out, f)
    return scene

# ---------------------------------------------------------------- prefab (player) export

def subtree_of(docs, root_tf, include_inactive=True):
    """Returns list of (gofid, transform_fid, depth) under root transform."""
    out = []
    def walk(tf, depth):
        d = docs.get(tf)
        if d is None or d.cls != 4: return
        td = d.data.get('Transform') or d.data
        goid = (td.get('m_GameObject') or {}).get('fileID')
        out.append((goid, tf, depth))
        for ch in (td.get('m_Children') or []):
            cid = (ch or {}).get('fileID')
            if cid: walk(cid, depth + 1)
    walk(root_tf, 0)
    return out

def export_player(ex, prefab_path):
    print('== player rig', flush=True)
    docs = parse_docs(prefab_path)
    gos = {fid: d for fid, d in docs.items() if d.cls == 1}
    comp = {}
    for go in gos.values():
        for c in (go.data.get('m_Component') or []):
            cf = (c.get('component') or {}).get('fileID')
            if cf: comp.setdefault(go.fid, []).append(cf)
    go_transform = {}
    for gofid, comps in comp.items():
        for cf in comps:
            if cf in docs and docs[cf].cls == 4:
                go_transform[gofid] = cf
    by_name = {d.name: fid for fid, d in gos.items() if d.name}

    world_cache = {}
    def world_matrix(tfid):
        if tfid in world_cache: return world_cache[tfid]
        d = docs.get(tfid)
        if d is None or d.cls != 4:
            return trs((0, 0, 0), (0, 0, 0, 1), (1, 1, 1))
        T = d.data
        lp = T.get('m_LocalPosition') or {}; lr = T.get('m_LocalRotation') or {}; ls = T.get('m_LocalScale') or {}
        def f3(x, dflt):
            try: return float(x)
            except Exception: return dflt
        p = (f3(lp.get('x', 0), 0), f3(lp.get('y', 0), 0), f3(lp.get('z', 0), 0))
        r = (f3(lr.get('x', 0), 0), f3(lr.get('y', 0), 0), f3(lr.get('z', 0), 0), f3(lr.get('w', 1), 1))
        s = (f3(ls.get('x', 1), 1), f3(ls.get('y', 1), 1), f3(ls.get('z', 1), 1))
        L = trs(p, r, s)
        fat = (T.get('m_Father') or {}).get('fileID', 0)
        W = mat_mul(world_matrix(fat), L) if fat else L
        world_cache[tfid] = W
        return W

    def active_chain(gofid):
        go = gos.get(gofid)
        if go is None: return False
        if int(go.data.get('m_IsActive', 1) or 0) == 0: return False
        t = go_transform.get(gofid)
        if not t: return True
        fat = (docs[t].data.get('m_Father') or {}).get('fileID', 0)
        if not fat: return True
        fd = docs.get(fat)
        if fd is None: return True
        pg = (fd.data.get('m_GameObject') or {}).get('fileID')
        if not pg: return True
        return active_chain(pg)

    def mat_of(gofid):
        for cf in comp.get(gofid, []):
            d = docs.get(cf)
            if d and d.cls == 23:
                rdata = d.data
                for m in (rdata.get('m_Materials') or []):
                    g = (m or {}).get('guid')
                    if g:
                        md = ex.load_material(g)
                        if md: return md
        return None

    bounds_min = [1e9]*3; bounds_max = [-1e9]*3

    def collect_subtree(root_go_name, want_active=True):
        """Returns list of dicts for mesh nodes under root (world-baked meshes + world matrix of each node)."""
        root_go = by_name.get(root_go_name)
        if root_go is None:
            print('  ! missing node %s' % root_go_name); return []
        out = []
        def walk(tf, path):
            d = docs.get(tf)
            if d is None or d.cls != 4: return
            td = d.data
            goid = (td.get('m_GameObject') or {}).get('fileID')
            go = gos.get(goid)
            nm = str(go.name) if go else '?'
            p2 = path + '/' + nm
            mf = [docs[c] for c in comp.get(goid, []) if docs.get(c) and docs[c].cls == 33]
            if mf:
                force = '/Legs/' in p2
                if not force and not active_chain(goid):
                    for ch in (td.get('m_Children') or []):
                        walk((ch or {}).get('fileID'), p2)
                    return
                mg = ((mf[0].data.get('MeshFilter') or mf[0].data).get('m_Mesh') or {})
                g = mg.get('guid')
                mp = ex.guid2path.get(g) if g else None
                if mp:
                    matd = mat_of(goid) or {'tex': None, 'color': (1, 1, 1, 1), 'st': (1, 1, 0, 0)}
                    tex_info = ex.export_texture(matd['tex']) if matd['tex'] else None
                    base = re.sub(r'[^A-Za-z0-9_.-]+', '_', nm)[:40]
                    fn = 'models/parts/%s_%d.cgm' % (base, goid % 100000)
                    W = world_matrix(tf)
                    if ex.mesh_to_cgm(mp, os.path.join(ex.out, fn), world=mirror(W)):
                        mesh2 = ex.parse_mesh(mp)
                        aabb = (mesh2.get('m_LocalAABB') if mesh2 else None) or {}
                        c0 = aabb.get('m_Center') or {}; e0 = aabb.get('m_Extent') or {}
                        try:
                            c = (float(c0.get('x', 0)), float(c0.get('y', 0)), float(c0.get('z', 0)))
                            e = (float(e0.get('x', 0)), float(e0.get('y', 0)), float(e0.get('z', 0)))
                        except Exception:
                            c, e = (0, 0, 0), (0, 0, 0)
                        Wm = mirror(W)
                        for dx in (-1, 1):
                            for dy in (-1, 1):
                                for dz in (-1, 1):
                                    wp = xform(Wm, (c[0]+dx*e[0], c[1]+dy*e[1], c[2]+dz*e[2]))
                                    for i in range(3):
                                        bounds_min[i] = min(bounds_min[i], wp[i])
                                        bounds_max[i] = max(bounds_max[i], wp[i])
                        out.append({'go': nm, 'path': p2, 'mesh': fn,
                                    'tex': tex_info[0] if tex_info else None,
                                    'color': [round(x, 3) for x in matd['color']],
                                    'w': [round(x, 5) for x in Wm],
                                    'active': active_chain(goid)})
            for ch in (td.get('m_Children') or []):
                walk((ch or {}).get('fileID'), p2)
        walk(go_transform[root_go], '')
        return out

    all_rig = collect_subtree('RudyContainer')
    rig = [p for p in all_rig if p['active'] and 'shadow' not in p['go'].lower()]
    rig_root_w = mirror(world_matrix(go_transform[by_name['RudyContainer']])) if by_name.get('RudyContainer') else [1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]
    # hands for view models
    arms_nodes = [p for p in all_rig if 'RudyHand' in p['path'] or 'RudyHandMesh' in p['path']]
    print('  rig parts=%d bounds=%s..%s' % (len(rig), [round(x, 2) for x in bounds_min], [round(x, 2) for x in bounds_max]), flush=True)

    # ---- weapon systems
    BWS = 'a7374b8130fb2cb7f282b2294cfc95e8'
    GIM = '54b7af6e882792789d7376436c9422ab'
    gunsystems = [d for d in gos.values() if d.name and d.name.endswith('_GunSystem')]
    print('  gun systems: %d' % len(gunsystems), flush=True)

    def resolve_clip(md, key):
        v = md.get(key)
        if isinstance(v, dict) and v.get('guid'):
            return ex.export_sound(v['guid'], key + '_' + v['guid'][:8])
        fid = v.get('fileID') if isinstance(v, dict) else None
        if fid:
            d = docs.get(fid)
            if d is not None and d.cls == 82:
                ad = d.data
                cl = (ad.get('m_audioClip') or {})
                if cl.get('guid'):
                    return ex.export_sound(cl['guid'], key + '_' + cl['guid'][:8])
        return None

    weapons = []
    for gs in gunsystems:
        goid = gs.fid
        name = gs.name[:-len('_GunSystem')]
        subtree_gos = []
        t = go_transform.get(goid)
        def walk(tf):
            d = docs.get(tf)
            if d is None or d.cls != 4: return
            td = d.data
            g2 = (td.get('m_GameObject') or {}).get('fileID')
            subtree_gos.append(g2)
            for ch in (td.get('m_Children') or []):
                walk((ch or {}).get('fileID') or 0)
        if t: walk(t)
        # parts
        parts = []
        root_w = mirror(world_matrix(t)) if t else [1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]
        for g2 in subtree_gos:
            go = gos.get(g2)
            if go is None: continue
            mf = [docs[c] for c in comp.get(g2, []) if docs.get(c) and docs[c].cls == 33]
            if not mf: continue
            mg = ((mf[0].data.get('MeshFilter') or mf[0].data).get('m_Mesh') or {})
            g = mg.get('guid')
            mp = ex.guid2path.get(g) if g else None
            if not mp: continue
            matd = mat_of(g2) or {'tex': None, 'color': (1, 1, 1, 1), 'st': (1, 1, 0, 0)}
            tex_info = ex.export_texture(matd['tex']) if matd['tex'] else None
            base = re.sub(r'[^A-Za-z0-9_.-]+', '_', go.name)[:40]
            fn = 'models/parts/w_%s_%d.cgm' % (base, g2 % 100000)
            W = world_matrix(go_transform[g2]) if g2 in go_transform else None
            if W is None: continue
            if ex.mesh_to_cgm(mp, os.path.join(ex.out, fn), world=mirror(W)):
                parts.append({'go': go.name, 'mesh': fn,
                              'tex': tex_info[0] if tex_info else None,
                              'color': [round(x, 3) for x in matd['color']],
                              'active': active_chain(g2)})
        # scripts in subtree
        st = {}
        for fid, d in docs.items():
            if d.cls != 114: continue
            md = d.data
            sg = ((md.get('m_Script') or {}).get('guid'))
            mgo = (md.get('m_GameObject') or {}).get('fileID')
            if mgo not in subtree_gos:
                continue
            if sg == BWS:
                st['maxAmmo'] = int(md.get('MAX_AMMO', 30) or 30)
                st['shootDuration'] = float(md.get('shootDuration', 0) or 0.12)
                st['isLoopShooting'] = int(md.get('isLoopShooting', 0) or 0)
                st['weaponClass'] = int(md.get('weaponClass', 0) or 0)
                ed = md.get('errorDelta') or {}
                try:
                    st['spread'] = (float(ed.get('x', 0) or 0), float(ed.get('y', 0) or 0))
                except Exception:
                    st['spread'] = (0.5, 0.5)
                st['shootSound'] = resolve_clip(md, 'shootSound')
                st['reloadSound'] = resolve_clip(md, 'reloadSound')
                st['dryFireClip'] = resolve_clip(md, 'dryFireClip')
                bp = md.get('bulletPivots') or []
                if bp and t:
                    pf = (bp[0] or {}).get('fileID')
                    if pf and pf in docs:
                        Wr = world_matrix(t)
                        Wp = world_matrix(pf)
                        Wri = mat_inv(mirror(Wr))
                        if Wri:
                            rel = xform(mat_mul(Wri, mirror(Wp)), (0, 0, 0))
                            st['muzzle'] = [round(x, 4) for x in rel]
            elif sg == GIM:
                gi = md.get('gunInfo') or {}
                params = gi.get('gunParams') or []
                if params:
                    p0 = params[0]
                    st['damage'] = float(p0.get('damage', 0) or 0)
                    st['accuracy'] = float(p0.get('accurancy', 0) or 0)
                    st['dps'] = float(p0.get('damagePerSecond', 0) or 0)
                    st['gunId'] = gi.get('gunId')
        gid = (st.get('gunId') or name).lower()
        weapons.append({'node': name, 'id': gid, 'parts': parts, 'stats': st,
                        'root_w': root_w})
        print('    %-24s parts=%2d dmg=%s ammo=%s snd=%s' % (name, len(parts), st.get('damage'), st.get('maxAmmo'), 'Y' if st.get('shootSound') else '-'), flush=True)

    # ---- damage/accuracy from standalone weapon prefabs (GunInfoMB lives there)
    prefab_dir = os.path.join(ex.root, 'Assets', 'Prefab')
    prefab_guninfo = {}
    for f in os.listdir(prefab_dir):
        if not f.endswith('.prefab'):
            continue
        pd_ = parse_docs(os.path.join(prefab_dir, f))
        for d in pd_.values():
            if d.cls == 114 and ((d.data.get('m_Script') or {}).get('guid')) == GIM:
                gi = d.data.get('gunInfo') or {}
                gid = gi.get('gunId')
                params = gi.get('gunParams') or []
                if gid and params:
                    p0 = params[0]
                    prefab_guninfo[str(gid).lower()] = {
                        'damage': float(p0.get('damage', 0) or 0),
                        'accuracy': float(p0.get('accurancy', 0) or 0),
                        'dps': float(p0.get('damagePerSecond', 0) or 0),
                        'price': gi.get('price'),
                    }
    name_to_prefab = {
        'g35': ['G35'], 'ak47': ['AK47'], 'sniper_ssg3000': ['SSG3000'], '3s_shotgun': ['3S'],
        'deserteagle': ['DesertEagle'], 'rocketlauncher': ['RocketLauncher'], 'knife': ['Knife'],
        'migigun': ['Mac10'], 'spas': ['CopSG'], 'fal': ['AK47'], 'sniper_1sn': ['1SN'],
        'bow1': ['Bow1'], 'crossbow': ['Crossbow'], 'cop_shotgun': ['CopSG'],
        'pirateminigun': ['PirMiniG'], 'blastert': ['BlasterT'], 'duobledeserteagle': ['DDEagle'],
        'grenadegun': ['GrenadeGun'], 'bigrevolver': ['BigRevolver'], 'knife2': ['Knife2'],
        'mac10': ['Mac10'], 'lightmachinegun': ['LMchGun'], 'axe': ['Axe'], 'aug': ['AUG'],
    }
    for w in weapons:
        gid = (w['stats'].get('gunId') or w['id'] or '').lower()
        keys = name_to_prefab.get(gid, [gid])
        for k in keys:
            if k and k.lower() in prefab_guninfo:
                w['stats']['damage'] = prefab_guninfo[k.lower()]['damage']
                w['stats']['accuracy'] = prefab_guninfo[k.lower()]['accuracy']
                w['stats']['dps'] = prefab_guninfo[k.lower()]['dps']
                break

    player = {'rig': rig, 'rig_root_w': rig_root_w,
              'hands': arms_nodes,
              'bounds_min': [round(x, 3) for x in bounds_min],
              'bounds_max': [round(x, 3) for x in bounds_max],
              'weapons': weapons}
    with open(os.path.join(ex.out, 'chicken.json'), 'w') as f:
        json.dump(player, f, indent=1)
    return player

def export_projectile(ex, prefab_path, out_id):
    docs = parse_docs(prefab_path)
    gos = {fid: d for fid, d in docs.items() if d.cls == 1}
    comp = {}
    for go in gos.values():
        for c in (go.data.get('m_Component') or []):
            cf = (c.get('component') or {}).get('fileID')
            if cf: comp.setdefault(go.fid, []).append(cf)
    go_transform = {}
    for gofid, comps in comp.items():
        for cf in comps:
            d = docs.get(cf)
            if d and d.cls == 4: go_transform[gofid] = cf
    for go in gos.values():
        for cf in comp.get(go.fid, []):
            d = docs.get(cf)
            if d and d.cls == 33:
                mg = ((d.data.get('MeshFilter') or d.data).get('m_Mesh') or {})
                g = mg.get('guid')
                mp = ex.guid2path.get(g) if g else None
                if not mp: continue
                matd = {'tex': None, 'color': (1, 1, 1, 1), 'st': (1, 1, 0, 0)}
                for cf2 in comp.get(go.fid, []):
                    d2 = docs.get(cf2)
                    if d2 and d2.cls == 23:
                        rdata = (d2.data.get('MeshRenderer') or d2.data)
                        for m in (rdata.get('m_Materials') or []):
                            gg = (m or {}).get('guid')
                            if gg:
                                md2 = ex.load_material(gg)
                                if md2: matd = md2; break
                tex_info = ex.export_texture(matd['tex']) if matd['tex'] else None
                fn = 'models/parts/%s.cgm' % out_id
                if ex.mesh_to_cgm(mp, os.path.join(ex.out, fn)):
                    return {'mesh': fn, 'tex': tex_info[0] if tex_info else None,
                            'color': [round(x, 3) for x in matd['color']], 'go': go.name}
        # no mesh: try sprite
    return None

def main():
    if len(sys.argv) < 3:
        print(__doc__); sys.exit(1)
    root, out = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
    map_name = sys.argv[3] if len(sys.argv) > 3 else 'SmallTown'
    ex = Extractor(root, out)
    ex.build_guid_map()
    scene = export_scene(ex, os.path.join(root, 'Assets', 'Scenes', map_name + '.unity'), map_name)
    player = export_player(ex, os.path.join(root, 'Assets', 'Resources', 'P_Player.prefab'))
    extras = {}
    for pid, name in (('EggGrenade', 'egg_grenade'), ('GrenadeGunBullet', 'egg_bullet'),
                      ('Missile1', 'missile'), ('GrenadeBonus', 'grenade_bonus'),
                      ('LifeHeartBonus', 'heart_bonus')):
        r = export_projectile(ex, os.path.join(root, 'Assets', 'Prefab', pid + '.prefab'), name)
        if r: extras[name] = r
    # sky + ui textures
    ui_texs = ('SimpleSky', 'RedDamage 1', 'ShootIcon2', 'circle-2thin', 'circle-1',
               'scope_PNG13047', 'GunFlash', 'sniper_mode', 'sniper_mode2',
               'Settings2', 'settings_icon', 'plus', 'Golden_Coin', 'ChatIcon2',
               'TouchpadSprite', 'ButtonSpacebarSprite', 'the_button', 'CarrerButtonUp',
               '1SN', '3S', 'AK47', 'AUG', 'Axe', 'BigRevolver', 'BlasterT', 'Bow1',
               'CopSG', 'Crossbow', 'DDEagle', 'GrenadeLauncher01', 'Knife', 'Knife2',
               'LMchGun', 'Mac10', 'PIRATE_BOSS_WEAPON', 'PirMiniG', 'SSG3000', 'RPG7')
    for tn in ui_texs:
        p = os.path.join(root, 'Assets', 'Texture2D', tn + '.png')
        if os.path.exists(p):
            qoi = os.path.join('textures', re.sub(r'[^A-Za-z0-9_.-]+', '_', tn) + '.qoi')
            try:
                r = png_to_qoi(p, os.path.join(ex.out, qoi))
                ex.textures['ui:' + tn] = (qoi, r[0], r[1])
            except Exception as e:
                print('ui tex fail', tn, e)
    # generic sounds
    for sn in ('ChickenSong', 'Jump', 'Footstep1', 'bomb_explosion2', 'MolotovExplosionQ',
               'hit02', 'hit04', 'hit07', 'hit08', 'scream7', 'scream8', 'scream9', 'scream10',
               'ricochet01', 'grenadeBeep', 'dirt', 'AmmoSound'):
        for ext in ('.ogg', '.wav'):
            p = os.path.join(root, 'Assets', 'AudioClip', sn + ext)
            if os.path.exists(p):
                base = re.sub(r'[^A-Za-z0-9_.-]+', '_', sn) + ext.lower()
                shutil.copyfile(p, os.path.join(ex.out, 'sounds', base))
                ex.sounds['gen:' + sn] = 'sounds/' + base
                break
    manifest = {
        'textures': {k: v for k, v in ex.textures.items()},
        'sounds': {k: v for k, v in ex.sounds.items()},
        'extras': extras,
    }
    with open(os.path.join(ex.out, 'manifest.json'), 'w') as f:
        json.dump(manifest, f, indent=1)
    print('textures=%d sounds=%d' % (len(ex.textures), len(ex.sounds)))
    # size report
    total = 0
    for dirpath, dirs, files in os.walk(out):
        for f in files:
            total += os.path.getsize(os.path.join(dirpath, f))
    print('TOTAL %.1f MB' % (total / 1e6))

if __name__ == '__main__':
    main()
