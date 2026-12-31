"""Makes the game's code library from the player's disc. install.py ROOT ISO [--skip-hash] [--regenerate] [--maps 1,2] [--jobs N] [--keep-work]
ROOT = the game folder. Prints the lines the launcher reads (`@step id percent done/total message`, `@now NN percent` of the map being made, `@map NN`, `@ready play`, `@fail`).
Order: compiler unpacked, boot + VU programs + first map -> generated/rac3_game.dll, then the other maps in story order, one library each
(generated/rac3_map_NN.dll). Every finished piece is kept, so a stopped run goes on; a map the game asks for (data/ready/wanted.txt) comes next."""
import argparse, ctypes, hashlib, json, msvcrt, os, re, shutil, subprocess as sp, sys, tarfile, threading, time, traceback
from pathlib import Path
HERE = Path(__file__).resolve().parent; sys.path.insert(0, str(HERE)); sys.dont_write_bytecode = True
import build_parts as B
SIZE, SHA1 = 4464115712, '5593eab45eac8814ce4b95fa1c23510fc0a21ebf'
FIRST, STORY = 1, [1, 2, 4, 3, 30, 31, 32, 33, 34, 35, 36, 7, 8, 28, 27, 9, 29, 5, 11, 23, 13, 12, 21, 10, 16, 17, 18, 19, 6, 14, 22, 20, 26]   # the same order as in the level packs
# the folders of the installed game: the game looks once at its start which ones are there
DATA = ['studio_weather', 'models_Surfaces', 'lush', 'mods', 'shared', 'lod', 'lod_actors', 'final_ids', 'sheet_tables', 'scenes', 'maps', 'ready']
OUT = threading.Lock()
# These three tools decide only HOW and in what order the code is made, so a finished library is judged by this word and not by their text. Whoever changes
# what comes out of one (other code, other compiler flags, another interface) changes its word: then every library is made again.
WORD = {'build_parts.py': 'build_parts 2', 'share_iso.py': 'share_iso 1', 'gen_game.py': 'gen_game 2'}
# The table of function bounds counts only when it is another one than the packages up to 0.5.0 had: their libraries keep their keys
BOUNDS = 'b38af2d9d10b37cf55233eaaed9e3430c2c3f14594fe1e1309a416b65132a122'
# Libraries made by the packages 0.3.0 and 0.4.0 stay valid: key counted with the words -> the key those packages wrote for the same sources
KNOWN = {
    '258c7bdb473bca80d51d92028e35f42d0521e11d89bc323a4666ec99f06351d0': '0e66c3301519c30c3ff663e487cb83f8576d9af1ce36220fd4830676dd0b3dee',
    '822733ce893909b3fa20b355e70e4bd70bc683693e1e24e886c5b87c445509be': '89fa675da99278a9cc76345ebec50942dc819451b53f4d8583352c8068d8e6e6',
    '2d04949d68fe89fe6fc40cebedae06fc34e2ded9780e7178301fbb1b93684e0c': 'd2fd04781fae8daec534b08af7ccdc2597d5024d74ea3d55c7bbe8adb54a8b5f',
    '8c247be3f1a5cff8c3b6e796ef0973d5517e93aaa8cf115e952d656eae2d01ec': '54e86410c15887ad092a2bc528729668a840a185599f9bf200ed9288078481ff',
    '91c74460aae31d0c031f7237a0a01e21458d757362fb5a0a437908284eb6205e': '408ffbcb0df7e091481d09e3d10c941003b0c2b709dc74f434c0f5d9a55cc8b9',
    'b83427abcc243e7c3ed057090c1b801a5f3d4915d49c6815216b6ea72657eb15': '4d328be8d2e01e9b4741529cecc7b4fc5fa5fb6c4e167d2a87aeb9c4ef2c3cf7',
    '364a58195278bffcc601736397bcf20536ffe84d13f7e0b1b2e72e8cd6bcc6e4': '3a2d3a50364092ccccda1dbccdcc659cd47f7986e42227f190e8e6d08023c162',
    '42ad8e435b3338489145a60a2f0fecdb911ffbf6a06cde5e0a9266fb40a6e127': '58be991479cbd6dcc56d809ad9fa2b616c1db3f2ea69e33b327520bc00720544',
    'dcfe5d2c8b78fafb5774cf877e7f46df33ade6f98c75f6f9c6cb980f328ab794': '1414138b9bd30a1b37f18107daa172e19d51131986227e92452da8310d465f58',
    '0cd73b1158c891d1bc8e59f5e366b810553836598c57c89b87da0199e9099d1d': 'e37ba41af17fa4cb23da913482beddecab31633ed2c967d13fa0d6f25add5a46',
    'a8eeaaf6ce6487737e3080e146ed21df09245cbfb7352b02b7bb459a102933bd': '7a11138cbddda8e147d5a2f3a6ff1cca85f2a3e69d1d8b5d564319319050ef05',
    '1fbc2ed6fd5cecaa71dc840e6577139b0bb62a70c78a644bfe15baca84ccb638': '4f67eccd26ab033a7c6ca5047ee1a25abcc47568de5d4d34f70c2a5f6ee514f8',
    'fdff558652c11a680814d54f145181dbbc785c8513055ebab2c9a632da1f0d2a': '4c394a9e7559299b66939a2679eab8199ff6205330a898abd0d7c675fd440ce2',
    'ca7824d90aed81236c880c1fd017c7fff7906250ab2a162d166a569b9ac6e253': '956b7b431c927d353cfc216cc095b716c9df7f28cf6fdded5d4e93101a310064',
    'ebfe03381bd7fb637183ffd50485cc5a2e768a0b3b635f2f890f73210bc5d095': 'ea264947337a042ec27c4d3239c3bbebf4f02f3a1a9b29b31f26c3dff6445d87',
    '380173371968a05ba677480e02b8b871bf56b40937d19eec8636a51abaec567c': '6f0040e19597f2de5cb2b51c39dfc650f0d879955c9cd028bd47563c1778e150',
    '798a3615290973926771adfd4ddd1bc8d5bfa3f64bf8e20d66dbd425b4bcb9cf': '4ec42c97ca1412da1c6f417c17cf683426ee3674a2a517bb76ddc7036c2bb253',
    '1d444e9857a50a9a00a06e98bab002306216cddfa3fba3bc2b5a6ac454255218': '838dc3ad1b4c9d4ee3e685262aba4f72e16ac8fb8f84e83fce1cab7c9d0890d5',
    '261931b0b5fba3a46e8204b5d337770905355a75c459f8f133311550763078d0': '108e53737ceb02ed3d0096c7d75fcfd758bf04caadc16b8f44755bc36ef44dcc',
    '170ff22b11f68ca1eaf644297ac3a47c62def617fb773a8588ee146368e31bf2': '008d54c134cafdab1a6914b707afd682521dce93b82180448ccdc6de582d9773',
    '09e264f60f2cef9905d0beefb0e4a91f1688ddbdb6a94eb1c3f2d0139517447a': '4e6ba1080e3ef378f33c042c394bf04ff70af0b62083dbb9a391e92ab1675cc0',
    'a103d8aa5c5d1677ccb15c8cd06fb882e1aec81fc3917092dd16c0c32889db58': '0e5789e9ab90b10bdf3011ea32266afccdbd6bd27a0a643aa684ecc6b5f0e106',
    'c4de4dba806f418982ed2097c9f706a52cdd492a92e5c140adfa073db224cb09': '093a4267d1fa9f83bc9ff56db8b20cd8d822d315cd1c1f1cb9d8df375c9e564b',
    '18d7be412f7712e5a40c65e1f3337f4a65ab926b7cb3d2b3e7feba79440871a5': 'fa522b8965c4c44737728c6c7aac552c0c93c6d272734e08f89ef2645306897a',
    '07ed6b25b6d8ffc3171f68063d045705627cf6bd1719c52b77e260353724375f': '9dec4586edfd971095151201e20e85484182dbcce7bf201aaeba02f520e1a0bc',
    'a2a783aae3fde8cc0215567ec57c69725d9fb8871d0b4ee5f46aa05f98c898e5': '152ae4f7b37645ecc1733d98ad9d464951ed6f37f3bd4bbb403ffd0151cd8fb0',
    'e17b49a6609b1e91ed5c873594c17d85e16608b67c97648e6d9204e7f0c844e5': 'cd8d7811ccb05de89b7542e00be7302e861a9bb49533744ee04fdc82c3ae5cfe',
    '26e2df70d6c9ddf351e23211f11ddd9b773140ed5127452f465f9e1bb9884115': 'fecd50fc426fd3baaecc0be95c9ad2c1a93f2d87ce1b25814ed9c434a4ed1a9e',
    '4d2f8bb6d352066d523e233dd5e761511f61fd0fd3fe6252a07828a376b86c35': '57b5015d64ba1c1e37c67bf7730ae36840a13f5b6f02546f89d477967519054d',
    'e7f821f882d7e0156a587b44da1499bba71eeaeededd94e13638ba3bf9e9a84f': 'b60837bb39cad21c12af67f87c0af305a0b6d7c852de4a14a6539ecc26ccac0d',
    'ae9460fc67ae6aa759cfcf1bb3236a6fc3085e968df0b0947e37b96854316694': '94aff1687a30ef8b5b2fa072f2bb06e27ee2103de351a60baa5b841b954ca3f7',
    '0b47828b0588e41bc78300ed7ae2f5b329557e800721d8aa7447f068736f2bcf': '8d8d4b6058ed464f7ec40bf700e7c3a3c641000120a17d4012bd9e7dd7532754',
    '831c264414fc33ce4ca5683c5a85a26923da5104136fd82639ecd0cd6fea6ec2': 'c6b141863152f527e8fab9a92b0b9260f8199548865be90099d217199a2a62cb',
    '1d10599363e662954e2a373d2cd9daa6781b0217b78bc49e6605ac9ae7181ef9': '9a30778d5370de43f4d9c8f7e92d825fb8842837db580a3436c3565f3f472d82',
    'b1171d6ed9413f2d2aad7fefca1b84a46a423e2dfcdc324374cdc889b92c89e9': '4cb4277199f847e07d93d6bf882139fce9b176f37d8a9ccbf5a1c4bb37933d73',
    '146480f3437f98f8669f1929b847a576fb874b250490e94033440b7df8154d4f': 'c32193a943b48136aa65afef945f836aa33a9299bdc052fbcd960e8eaa6d8e76',
    '1cec7050a5a090b1a6d86c51de638caab91849849afbb51e91f14ebeacc82817': '76c461782ad479f4f70f4d9213ea18f12ebf0510d0753efb70378735c1f9bb70',
    'a66d2018fc976f611f23d83c712198d4f0ae90eb50235bbadce3187f49d20599': 'efd9562e1e0eb70296a4d7083ccb5ec4aa3e6d4d2a7145812540c682120023d7',
    'a5e5ca69054f3463c42fc846e1002cfdd9dc229f801ffb118f375360d4795c99': '48fdd1f1a2904a84c264856128a3260f9a8cce0acfe250dfc5302568dfeb3a2c',
    'b7d14745df17fb0210f30f91fbd6b82e18f2ec0fc9a2c2cd8e6694b2413739e8': 'cba53392996cd6573973c3c7733efca7a6823f40699b9b62765a827b8c027631',
    '65eefb7a92712950066db401b46a27b2422a4a8b500bb04f2e16db01aaa6c20b': '729c779ceec7d076693080d947d1036c0ffcd0c9c419baa0f9133b82263e45ad',
    'c9fe3ca8879199c515131fbe844e8cf1852848e40c2084f28357c7b0d7b1a9cf': '0769785afbd060e98245d575472c1bd9071f2995c7438ecec9b6e96d7d161417',
    '5ab6a9423fc4ee875b88ea8eaedc20ddc11846b93a9b56f0dd524c4ab65dcaae': '17611ba2337373f9f09e0ccc950526f401b21447868ea27da2c70d986b4f22d6',
    '4c4ca49b881121d02bd50addd836f358b2bf35d7facc16c694271ec4218ac4cc': '39c2cf16330a712c25852009186071ffe3df6d7be36160c9389696d9aacc01ae',
    '475048f3a7291c2d538ceec1dff979574d845ecae5cb1735847d60631f13c64b': '8f9732c03778254e0acbe430f50e3a8577246023ebb4df12d4cabb1e2dad00ea',
    'b9bf8c0611b1b2164e5c846702cfe798a2452ad5ec20ade9586007876df54040': '680a731a223aa8c1b40febdaf3b1d56296c775637559b20bdf8446be5a2bd0cb',
    '3a3beab5707d6eac7ccbdf9e18326e86675bea8b15539a0d037539d69c5f7a73': '1a9c3871eab5a0c33b244b8dfdf0ffee55fe80ffea212811ebe414e40b84fe56',
    'a4bac4484f486e01999ea9ed287c42252dd9365dc9bd3b5313b1deff89236dc9': '80eea32fc57d51e7cd5a0fb497d8e628a79125a841269c9a70ab8f676472d850',
    '49fd093f9d26308bdc034e38ae300151aaa843de2531d121ea3412bfe266d5e2': '99a8181853558f2201f4f2dac054b88ff347e51ef9171b6de8f897f7af17c8c1',
    '39d6076fc47dcf60bfe1d2f7c6cb969fc11b4d31bdb19007ff3eba74494e2e7a': '4bf862501e19eb0ecaebd07c37c4738eda7d20867f41e429ee198965dc00fe81',
    'e32a6ba648c56f779d93cc8b632f707f1ad25089fdba910a4b29b7297a6586e7': '360d172515fc2afe796d478dfe51b3e7157d83f36292520a78fc1b6269dfb7a4',
    '05edf996a5e3deb062fa8e21aeebc3960f2908e3e1c73ff62d169fdf7b660739': 'd428e5ff32ba06b4e26f9f61c18cae7341ab5f4fb9bc36d163007c0294666a8d',
    '85b7278cd39b8ccc8e114fe03bf977845ebc08cde680ff28e276c029efba0746': '7c2feab53083ce444057529d35088e1d087fa01564b2b7db8d5bde07e9f20293',
    '5ea6e49cf3b1a70909369878cc75b00ccb1cffdd1c004c1d5c3f088503a6069f': 'd337c4b27d6c9d20ed3ab4f7fb4c1050934df42b87f67b6e4fbaed8616e1a1bd',
    '5b88e8baf3157c3acd2b14eb46488062e5b29ab48488feaffb1439bb2902ce10': '9e9d0b3f6b46dfaf8360871171026129dec2b80e58f5ccadb070377ce302ca5a',
    'b9581ecf9db8f9bead3c8c5f74fb39608341b070a911adce17f5c67fc322241a': 'a11ad28f58c6995864c4352ebf55b6b1385f05046b79177e2c5588a24d9cb446',
    '0e6b93e606210164066e491e8b6472d942955b0d206b77658aa20c1bb899805d': '9e16667ab61f9fc90c2b3197a8432efff8d0f32a698a4df7efafd16a31e3ce77',
    'cfe7d3508faa699f8712792f8459b08a792c413f175455bd86821f60537f589f': '841dd8bd4ff42f3e7415af6f34cf6d77d8c37071c942563f75cbbd27b6210994',
    '6c2a25a30da20074189f6716bf4b35d9eea9f242ed1b02175330a73ddf4a3cc8': 'f237fc95aa131265078a94a29c73a5e9e3c04fc8a606643e4610d5729ff46f84',
    'd9fad4622aa7b30b20841222452c7426b6799ef6c001022173d67dc5aae07d32': 'c29ada8fbcbffe3e0f315bd6f80b3dc7dad434552acf63c5008ca49b48ccdce4',
    'c222f4b872883ab0214ee956445ba3b984a4ecdf64310aa2d4f86e043c3b9e13': 'b2a053b8f2d54472d45bd8b5c2c943ae66c1962a516be5aab11e1a14aa400a46',
    '3d9276f82d77c13354992021db91124256952e25aa4503b5d3e0af01a22c05c5': '208e6af1c8dc865847ba66b74ce6036693e317c13bf90b4ff671b15025cd94b9',
    '4e571344385e6a24e15880dd8cddb50d1091f918dc36d938a32c026ea176bbdc': 'fd573069f716f700674d869e06b92e3aae2ba9e57a3bd8e68131c42e1310ebf0',
    '842f682e772f75919a48d1251f2698f379dba377a821baf6bfc3ce9707b0fadb': 'c037bb08aa19f75dda831c3c7524f73151280be1fcb171c771c0f0997c525da3',
    '7617049383260a83f99d3b78ed006d4461278b88f8d013720f7fdbf2d80e4946': 'b558cb5dce038d4e9c370de49c10bc73104ec3d4ef424bd785e414a97e645660',
    '7c7682614713c3a313309e3e6a9209b0e56f3f958383464c91cf890f005c17c9': 'facb4b7592851f2f249bc38b0e48429263e3f40fe04b36f5dfc18e9b81fa4304',
    'c181d3901a8e8d23b8f395d5c7d5ed3fe5aa0e91c0c97fa559a63740c16278a5': '9664d112967eb88fccb59fc842706ff4816f62365d24a3579fc2c04d8d614c85',
    '6c588af9ecc80453288af65df4373408b5f357d304b8afeba171aaa097557e91': 'f4afe4ee432a5f272ca97f308ecd38d51b55d70c52a0cf468d0b97edf2684673',
}


def say(s):
    with OUT:
        print(s, flush=True)


def step(i, d, t, msg='-'):
    say('@step %s %d %d/%d %s' % (i, 100 * d // max(t, 1), d, t, msg))


class Fail(Exception):
    """work: damaged files of an earlier run in generated/work can be the cause."""
    def __init__(s, text, where='game', work=False):
        super().__init__(text); s.where = where; s.work = work


CRASH = 'its own code crashed'   # begins the reason when a library could not be opened because of that
# Faults of the PC, not of our files: disk full, no memory, a file held by another program, Windows shutting down. The finished pieces stay.
PC = re.compile(r'(?:os error|WinError|Errno) (?:5|8|13|14|28|32|33|112|225|1224|1450|1455)\b|exit (?:1073807364|3221225786|3221225794)\b'
                r'|MemoryError|out of memory|memory allocation|no space|not enough space|permission denied|access is denied', re.I)

LOW = 20 << 30   # so little free room that the packing goes before everything else (Along)


def put(q, b, sure=False):
    """Writes only what differs, under another name first. sure: on the disk before it takes its name, so that a power cut leaves the old or the new text."""
    if isinstance(b, str):
        b = b.encode('utf-8')
    q.parent.mkdir(parents=True, exist_ok=True)
    if not q.exists() or q.read_bytes() != b:
        t = q.with_name(q.name + '.new')
        with open(t, 'wb') as f:
            f.write(b)
            if sure:
                f.flush(); os.fsync(f.fileno())
        os.replace(t, q)


def read_notes(p):
    """rac3_game.json: map -> key of its finished library, 'sums': map -> SHA-256. Missing or damaged = empty: nothing is known, so everything is made again.
    One that is there and cannot be read is a fault of its own (OSError), not an empty one."""
    for wait in (0.3, 1, 3, 0):
        try:
            d = json.loads(p.read_text(encoding='utf-8')); break
        except (FileNotFoundError, ValueError):
            return {'sums': {}}
        except OSError:
            if not wait:
                raise
            time.sleep(wait)
    d = d if isinstance(d, dict) else {}
    return dict(d, sums=d['sums'] if isinstance(d.get('sums'), dict) else {})


def lib_name(l):
    return 'rac3_game.dll' if l == FIRST else 'rac3_map_%02d.dll' % l


def there(p):
    """False only when there is no such file; a file Windows does not let us look at is a fault (OSError)."""
    try:
        p.stat(); return True
    except FileNotFoundError:
        return False


def bring_back(gen):
    """A library that lost its name when its replacement was cut off gets it back; left-over files of a replacement go. Only names this program gives."""
    ours = {lib_name(l) for l in STORY}
    for o in sorted(gen.glob('rac3_*.dll.*.old'), reverse=True):   # the newest first
        m = re.fullmatch(r'(rac3_\w+\.dll)\.\d+\.old', o.name)
        if not m or m[1] not in ours:
            continue
        d = gen / m[1]
        try:
            o.unlink() if d.exists() else os.replace(o, d)
        except OSError:   # the running game still has it open
            pass
    for n in [*(Path(n).with_suffix('.new').name for n in sorted(ours)), 'rac3_game.json.new']:
        try:
            (gen / n).unlink(missing_ok=True)
        except OSError:   # written anew when it is needed
            pass


def place(tmp, dll):
    """The finished library takes its name in one step: whatever happens, the old or the new one is there."""
    try:
        return os.replace(tmp, dll)
    except PermissionError:   # the game has it open: that is allowed when the open file keeps a second name
        if not dll.exists():
            raise
    old = dll.with_name('%s.%d.old' % (dll.name, time.time()))
    try:
        os.link(dll, old)
    except OSError:   # a drive without second names: two steps, bring_back() mends a cut between them
        os.replace(dll, old)
    try:
        os.replace(tmp, dll)
    except OSError:
        if not dll.exists():
            os.replace(old, dll)
        raise


class Offer(ctypes.Structure):   # gamelib.rs `Offer`, as far as adopt() compares it
    _fields_ = [('magic', ctypes.c_uint64), ('abi', ctypes.c_uint32), ('disc', ctypes.c_uint32), ('rustc', ctypes.c_void_p), ('rustc_len', ctypes.c_size_t),
                ('shape', ctypes.c_size_t * 14), ('sources', ctypes.c_uint64), ('vu1', ctypes.c_uint64)]


@ctypes.CFUNCTYPE(None)
def never():   # stands for the twelve functions of the game that a library gets when it is opened; it calls none of them before the game has taken it
    os._exit(9)


def tell(files):
    """In a process of its own (install.py @offer FILES): opens each library as the game does and prints one line each: {"offer": what it says about itself},
    {"no": why it is no library of this game} or {"error": why Windows did not open it now}."""
    ctypes.windll.kernel32.SetErrorMode(0x8007); slow = (ctypes.c_void_p * 12)(*[ctypes.cast(never, ctypes.c_void_p).value] * 12)
    for f in files:
        try:
            go = ctypes.WinDLL(f).rac3_game_open; go.restype = ctypes.POINTER(Offer); go.argtypes = [ctypes.c_void_p, ctypes.c_uint32]; o = go(slow, 6)
            if o and o.contents.magic == 0x3142494c33434152:
                o = o.contents
                r = {'offer': {'abi': o.abi, 'disc': o.disc, 'rustc': ctypes.string_at(o.rustc, min(o.rustc_len, 400)).decode('latin-1'), 'shape': list(o.shape), 'sources': o.sources, 'vu1': o.vu1}}
            else:
                r = {'no': 'it is of another version'}
        except AttributeError:
            r = {'no': 'it is no library of this game'}
        except OSError as e:   # 11, 193: no whole program file
            c = e.winerror; r = {'no': str(e)} if c in (11, 193) else {'error': str(e) if c and 0 < c < 1 << 31 and c not in (998, 1114) else CRASH + ' (%s)' % e}
        print(json.dumps(r), flush=True)


class Group:
    """Processes that end together with all they have started (a Windows job)."""
    def __init__(s):
        s.k = ctypes.WinDLL('kernel32'); s.k.CreateJobObjectW.restype = ctypes.c_void_p; s.h = ctypes.c_void_p(s.k.CreateJobObjectW(None, None))
        b = (ctypes.c_uint32 * 36)(); b[4] = 0x2000; s.k.SetInformationJobObject(s.h, 9, b, 144)   # they also end when this program is ended

    over = False

    def calm(s, u):
        """All of them, those that start later too, beside u (build_parts.place)."""
        p, m = B.place(u); b = (ctypes.c_uint32 * 36)(); b[4] = 0x2020 | (0x10 if m else 0); b[12] = m & 0xffffffff; b[13] = m >> 32; b[14] = p; s.k.SetInformationJobObject(s.h, 9, b, 144)

    def run(s, c, low):
        if s.over:
            raise B.Stopped()
        p = sp.Popen(c, stdout=sp.PIPE, stderr=sp.PIPE, text=True, encoding='utf-8', errors='replace', stdin=sp.DEVNULL, creationflags=sp.CREATE_NO_WINDOW | (sp.BELOW_NORMAL_PRIORITY_CLASS if low else 0))
        s.adopt(p); o, e = p.communicate(); return sp.CompletedProcess(c, p.returncode, o, e)

    def adopt(s, p):
        s.k.AssignProcessToJobObject(s.h, ctypes.c_void_p(int(p._handle)))
        if s.over:   # ended while this one was started
            s.end()

    def end(s):
        s.over = True; s.k.TerminateJobObject(s.h, 1)


def py(what, *c, group=None, low=False):
    r = (group or Group()).run([sys.executable, '-I', '-X', 'utf8', '-B', *map(str, c)], low)
    if r.returncode:
        t = (r.stdout + r.stderr)[-3000:]; say(t); raise Fail('The %s on your disc image could not be read.' % what, work=not PC.search(t))
    return r.stdout


class NoLevels:
    """Stands for Levels when every pack is unpacked and every file is there with its values: the level tool is not started again (it does not know the packed files)."""
    rc = 0; said = False

    def __init__(s):
        s.first = threading.Event(); s.first.set(); s.p = s; say('@done level-first'); say('@done levels')

    def poll(s):
        return 0

    def join(s):
        pass


class Levels(threading.Thread):
    """tools/levels.exe: fills the downloaded level files with the values from the disc, as the launcher unpacks them. Runs beside the
    code step and ends when generated/packs_done.txt is there and nothing is left to fill."""
    def __init__(s, exe, iso, root):
        super().__init__(daemon=True); s.first = threading.Event(); s.more = threading.Event(); s.rc = None; s.said = False; s.root = root
        s.p = sp.Popen([str(exe), 'run', iso, str(root / 'data'), str(root)], stdin=sp.DEVNULL, stdout=sp.PIPE, stderr=sp.STDOUT, text=True, encoding='utf-8', errors='replace', creationflags=sp.CREATE_NO_WINDOW)

    def beside(s):
        """It puts itself below normal. The first planet's code is compiled at normal priority, and the game needs that planet's data as much: until then the two are
        equal. Later it makes room for a game that is open, like the compilers."""
        k = ctypes.WinDLL('kernel32'); was = None
        while not s.first.wait(1):
            k.SetPriorityClass(ctypes.c_void_p(int(s.p._handle)), 0x20)
        B.calm(s.p._handle, None)
        while s.p.poll() is None:
            u = B.user(s.root)
            if u != was:
                was = u; B.calm(s.p._handle, u)
            time.sleep(1)

    def run(s):
        threading.Thread(target=s.beside, daemon=True).start()
        for l in s.p.stdout:
            say(l.rstrip()); s.said |= l.startswith('@fail')
            if l.startswith('@done level-first'):
                s.first.set()
            if re.match(r'@map \d+ data', l):   # finished files that can be packed
                s.more.set()
        s.rc = s.p.wait(); s.first.set(); s.more.set()


def sources_mark(library):
    """The sum over the source texts that the game and a library compare when the game starts (gamelib.rs SOURCES), as it stands in both files."""
    g = library / 'runtime/oracle/src/gamelib.rs'; t = g.read_text(encoding='utf-8'); i = t.index('pub const SOURCES'); h = 0xcbf29ce484222325
    for n in re.findall(r'include_bytes!\("([^"]+)"\)', t[i:t.index('};', i)]):
        for b in (g.parent / n).read_bytes().replace(b'\r', b''):
            h = (h ^ b) * 0x100000001b3 & 0xffffffffffffffff
    return h.to_bytes(8, 'little')


def damage(e):
    """Can damaged files in generated/work be the cause of this fault?"""
    return e.work if isinstance(e, Fail) else e.winerror in (2, 3, 23, 193, 1392) if isinstance(e, OSError) else not PC.search(str(e))


class Along(threading.Thread):
    """Packs the files of every finished level while the next ones are still downloaded and filled: without it the drive has to hold the whole game in its plain form
    before the first file gets smaller. A file the level tool still works on is called NAME.part, and the packer does not take those. With room to spare the packer stays
    behind everything else. With less than LOW free it goes first, also while somebody plays: the level tool, which is faster, rests until the pass is done, so never more
    than about one level lies there unpacked."""
    def __init__(s, lv, tidy, root):
        super().__init__(daemon=True); s.lv = lv; s.tidy = tidy; s.root = root; s.group = Group(); s.held = None; s.start()

    def short(s):
        return shutil.disk_usage(s.root).free < LOW

    def hold(s, on):
        n = ctypes.WinDLL('ntdll'); h = ctypes.c_void_p(int(s.lv.p._handle))
        if on and not s.held:
            if s.held is None:   # a resting tool must not outlive an installer that is ended by force
                Group.adopt(s.group, s.lv.p)
            n.NtSuspendProcess(h); s.held = True
        elif not on and s.held:
            n.NtResumeProcess(h); s.held = False

    def beside(s, p):
        """Again and again while the packer p works: it puts itself at idle priority when it starts."""
        if s.short():
            s.hold(True); B.calm(p._handle, B.user(s.root))

    def run(s):
        while not s.group.over:
            new = s.lv.more.wait(10); s.lv.more.clear()   # not every list of files is announced: with little room it looks by itself
            if s.lv.rc is not None:   # the last pass takes the rest
                return
            if new or s.short():
                try:
                    s.tidy(s)
                finally:
                    s.hold(False)

    def end(s):
        s.group.end(); s.lv.more.set(); s.join(60)


class Blank(threading.Thread):
    """Gives the room of files that are still empty back to the drive. The launcher unpacks the level files as NAME.part, and most of them are nothing but zeros until
    levels.exe has filled them from the disc: about 80 GB of the whole game. Here those zeros become holes (a sparse file), which read the same and take no room.
    levels.exe only reads NAME.part and writes the finished file beside it, so nothing it makes can be hit. A file is whole once the launcher has noted it in
    data/.packs (name, sha256, bytes, time); its time stays. Where the drive knows no holes (exFAT) nothing changes."""
    STEP, PIECE = 16 << 20, 1 << 16   # NTFS gives room back in pieces of 64 KB

    def __init__(s, lv, data):
        super().__init__(daemon=True); s.lv = lv; s.data = data; s.at = {}; s.sums = {}; s.marks = [hashlib.sha256()]; k = s.k = ctypes.WinDLL('kernel32', use_last_error=True)
        p, d = ctypes.c_void_p, ctypes.c_uint32
        k.CreateFileW.restype = p; k.CreateFileW.argtypes = [ctypes.c_wchar_p, d, d, p, d, d, p]; k.DeviceIoControl.argtypes = [p, d, p, d, p, d, p, p]
        k.SetFileTime.argtypes = [p, p, p, p]; k.GetFileTime.argtypes = [p, p, p, p]; k.GetVolumeInformationByHandleW.argtypes = [p, p, d, p, p, p, p, d]; s.start()

    def open(s, f, write=False):   # nobody is kept from renaming or deleting the file meanwhile
        h = s.k.CreateFileW(str(f), 0xC0000000 if write else 0x80000000, 7, None, 3, 0, None)
        if h in (None, ctypes.c_void_p(-1).value):
            raise ctypes.WinError(ctypes.get_last_error())
        return os.fdopen(msvcrt.open_osfhandle(h, os.O_BINARY | (os.O_RDWR if write else os.O_RDONLY)), 'r+b' if write else 'rb', 0)

    def zeros(s, n):
        """The sha256 of n zeros."""
        if n not in s.sums:
            while len(s.marks) <= n // s.STEP:
                h = s.marks[-1].copy(); h.update(bytes(s.STEP)); s.marks.append(h)
            h = s.marks[n // s.STEP].copy(); h.update(bytes(n % s.STEP)); s.sums[n] = h.hexdigest()
        return s.sums[n]

    def noted(s):
        """What the launcher has delivered since the last look: (name, sha256, bytes)."""
        for f in (s.data / '.packs').glob('*.*'):
            try:
                n = f.stat(); old = s.at.get(f, 0)
                if f.suffix == '.log':   # grows line by line
                    with s.open(f) as h:
                        h.seek(old if old <= n.st_size else 0); b = h.read()
                        b = b[:b.rfind(b'\n') + 1]; s.at[f] = h.tell() if not b else (old if old <= n.st_size else 0) + len(b)
                    for l in b.decode('utf-8', 'replace').splitlines():
                        q = l.split('\t')
                        if len(q) > 2 and q[2].isdigit():
                            yield q[0], q[1], int(q[2])
                elif f.suffix == '.json' and old != n.st_mtime_ns:   # a pack that is complete
                    with s.open(f) as h:
                        j = json.loads(h.read())
                    s.at[f] = n.st_mtime_ns
                    for name, q in j['files'].items():
                        yield name, q[0], q[1]
            except (OSError, ValueError, LookupError, TypeError, AttributeError):   # being written: at the next look
                continue

    def thin(s, f, sum_, size):
        """False: this drive knows no holes."""
        n = os.stat(f)
        if n.st_size != size or n.st_file_attributes & 0x200:   # not that file, or done
            return True
        got = ctypes.c_uint32()
        with s.open(f, True) as h:
            w = msvcrt.get_osfhandle(h.fileno()); flags = ctypes.c_uint32(); s.k.GetVolumeInformationByHandleW(w, None, 0, None, None, ctypes.byref(flags), None, 0)
            if not flags.value & 0x40:
                return False
            was = ctypes.c_uint64(); s.k.GetFileTime(w, None, None, ctypes.byref(was)); s.k.SetFileTime(w, None, None, ctypes.byref(was))   # set by hand it stays through this handle
            holes = [(0, size)] if s.zeros(size) == sum_ else []
            if not holes:
                at = 0
                while b := h.read(s.PIECE):
                    if not b.strip(b'\0'):
                        if holes and holes[-1][1] == at:
                            holes[-1] = (holes[-1][0], at + len(b))
                        else:
                            holes.append((at, at + len(b)))
                    at += len(b)
            if holes and s.k.DeviceIoControl(w, 0x900C4, None, 0, None, 0, ctypes.byref(got), None):   # FSCTL_SET_SPARSE
                for a, e in holes:   # FSCTL_SET_ZERO_DATA
                    s.k.DeviceIoControl(w, 0x980C8, (ctypes.c_int64 * 2)(a, e), 16, None, 0, ctypes.byref(got), None)
        return True

    def run(s):
        while s.lv.rc is None:
            for name, sum_, size in s.noted():
                if name.endswith('.part') and size >= s.PIECE:
                    try:
                        if not s.thin(s.data / name, sum_, size):
                            return
                    except OSError:   # filled already
                        pass
            time.sleep(1)


class Reader(threading.Thread):
    """Reads the code of the further maps from the disc while the compilers are at work already, one group of maps after the other: jobs = [(name, function)]."""
    def __init__(s, jobs, root):
        super().__init__(daemon=True); s.root = root; s.jobs = jobs; s.there = {n: threading.Event() for n, _ in jobs}; s.group = Group(); s.fault = None; s.start(); threading.Thread(target=s.beside, daemon=True).start()

    def beside(s):   # makes room for a game that is open, like the compilers
        was = None
        while s.is_alive():
            u = B.user(s.root)
            if u != was:
                was = u; s.group.calm(u)
            time.sleep(1)

    def run(s):
        try:
            for n, f in s.jobs:
                if s.group.over:
                    raise B.Stopped()
                f(s.group); s.there[n].set()
        except BaseException as e:   # told by whoever waits for it
            s.fault = e; [e.set() for e in s.there.values()]

    def wait(s, n, stop):
        while not s.there[n].wait(0.5):
            if stop():
                raise B.Stopped()
        if s.fault:
            raise s.fault

    def end(s):
        s.group.end(); s.join(60)


class Install:
    def __init__(s, a):
        s.a = a; s.lv = None; s.along = None; s.go = None; s.reader = None; s.builder = None; s.root = Path(a.root).resolve(); s.iso = str(Path(a.iso)); s.gen = s.root / 'generated'; s.W = s.gen / 'work'; s.tc = s.gen / 'compiler'
        s.src = HERE / 'library'; s.T = s.W / 'tree'; s.hot = HERE / 'hot'; s.W.mkdir(parents=True, exist_ok=True); s.keys = {}; s.checks()
        s.older = any(s.W.iterdir())   # work of an earlier run: a power cut may have damaged it behind its marks
        with open(HERE / 'compiler.tar.xz', 'rb') as f:   # another compiler = another folder content and other libraries
            s.tcid = hashlib.file_digest(f, 'sha256').hexdigest()
        s.mark = sources_mark(s.src); h = hashlib.sha256(SHA1.encode())
        for f in [HERE / 'gen_vu.py', HERE / 'recgen_iso.py', *sorted((HERE / 'vu').rglob('*.*'))]:
            if f.is_file():
                h.update(f.name.encode() + f.read_bytes())
        s.vu = s.W / ('vu_' + h.hexdigest()[:12])   # the graphics code read by other tools is never taken for ours

    def checks(s, tools=HERE):
        """What the libraries are compared with. fits.json: the values of the exe of this package (our own tool writes it); a package without it: what the exe holds."""
        s.seen = {}; s.told = set(); s.exe = tools.parent / 'rac3-play.exe'; s.holds = {}; s.want = None
        if there(tools / 'fits.json'):
            try:
                s.want = json.loads((tools / 'fits.json').read_text(encoding='utf-8')); [s.want[k] for k in ('abi', 'disc', 'rustc', 'shape', 'sources', 'vu1')]
            except (ValueError, LookupError, TypeError):
                raise Fail('The download is not complete (tools\\fits.json is damaged). Please install again.', 'check') from None

    def in_exe(s, *what):
        """Does the exe hold all these bytes? It is read once for all that is asked together, and never twice for the same."""
        if new := [b for b in what if b not in s.holds]:
            exe = s.exe.read_bytes() if there(s.exe) else None; s.holds.update((b, exe is None or b in exe) for b in new)
        return all(s.holds[b] for b in what)

    def disc(s):
        p = Path(s.iso)
        if not p.is_file():
            raise Fail('The disc image was not found: %s' % s.iso, 'check')
        if p.stat().st_size != SIZE:
            raise Fail('This is not the European disc of Ratchet & Clank 3 (SCES-52456), or the image is not complete.', 'check')
        if s.a.skip_hash:
            return
        h = hashlib.sha1(); n = 0
        with open(p, 'rb') as f:
            while b := f.read(16 << 20):
                h.update(b); n += len(b)
                if n % (256 << 20) == 0:
                    step('check', n >> 20, SIZE >> 20)
        if h.hexdigest() != SHA1:
            raise Fail('This disc image is damaged or another version. The European disc SCES-52456 is needed.', 'check')

    def compiler(s):
        pack = HERE / 'compiler.tar.xz'; mark = s.tc / 'complete.txt'; want = s.tcid
        if mark.exists() and mark.read_text() == want:
            return
        tmp = s.gen / 'compiler.new'; shutil.rmtree(tmp, ignore_errors=True); shutil.rmtree(s.tc, ignore_errors=True)
        with tarfile.open(pack, 'r|xz') as t:
            for k, m in enumerate(t):
                t.extract(m, tmp, filter='data')
                if k % 10 == 0:
                    step('tools', min(k, 99), 100)
        (tmp / 'complete.txt').write_text(want); os.replace(tmp, s.tc)

    def generate(s, out, levels, share, group=None, low=True):
        jobs = max(1, min(12, (os.cpu_count() or 2) // 2, int((B.free_gb() - 2) / 0.2)))   # one takes 0.17 GB (measured)
        g = [HERE / 'gen_game.py', s.iso, out, s.T / 'runtime/oracle', '--jobs', jobs, '--chunk', '12000' if share else '4000', '--levels', ','.join(map(str, levels)), '--hotdir', s.hot]
        py('game code', *g, *([] if share else ['--no-share']), group=group, low=low and bool(group))

    def shared_source(s):
        """The parts every library needs: the interface, ee-oracle with the VU0 programs, the engine's VU1 files, one crate per VU1 program."""
        ora = s.T / 'runtime/oracle'; gs = s.T / 'rac-rs/src/engine/gsfull'; V = s.W / 'vu1'; x3 = ['--cfg', 'feature="only-rc3"']; mine = ('vu0_prog1.rs', 'vu0_prog9hi.rs', 'skinff_ee.rs')
        for f in (s.vu / 'vu').glob('*.rs'):
            if f.name.startswith('vu1'):
                put(gs / f.name, f.read_bytes())
            elif f.name not in mine:
                put(ora / 'src' / f.name, f.read_bytes())
        for n in mine:
            put(ora / 'src' / n, (ora / 'src/split' / n).read_bytes())
        path = str(s.tc / 'lib/rustlib/x86_64-pc-windows-gnu/bin') + os.pathsep + os.environ['PATH']
        r = sp.run([str(s.tc / 'bin/rustc.exe'), '-vV'], capture_output=True, text=True, env=dict(os.environ, PATH=path), creationflags=sp.CREATE_NO_WINDOW)
        v = dict(l.split(': ', 1) for l in r.stdout.splitlines() if ': ' in l)
        s.env = {'EE_RUSTC': '%s %s %s' % (v['release'], v['commit-hash'], B.TARGET), 'CARGO_MANIFEST_DIR': '.'}
        if not s.in_exe(s.env['EE_RUSTC'].encode()):   # nothing this compiler makes could ever start this game
            raise Fail('The files of the game do not belong together. Please download the game again.', 'check')
        for n in ('vu1.rs', 'vu1_kick.rs', 'vu1_efu.rs', 'vu1_path.rs', 'vu1aot.rs', 'vu1aot_dump.rs'):
            t = (gs / n).read_text(encoding='utf-8'); put(V / 'core/orig' / n, (gs / n).read_bytes()); t = re.sub(r'\bpub\((?:crate|super)\) (?!use \{)', 'pub ', t)
            if n == 'vu1aot.rs':
                i = t.index('/// `fin` on 4 lanes: exponent'); macros = t[i:t.index('pub(crate) use {', i)].replace('$crate', '::vu1core')
            put(V / 'core/gsfull' / n, t.replace('include_bytes!("vu1', 'include_bytes!("../orig/vu1'))   # the mark both sides compare is over the unchanged text
        put(V / 'core/gsfull/vu1aot_gen_r3.rs', 'pub static PROGS: &[super::Native] = &[];\n')
        put(V / 'core/lib.rs', '#![allow(warnings)]\npub mod gsfull {\n    pub mod vu1;\n    mod vu1_path;\n    pub mod vu1aot;\n}\n')
        p = {'ee_core': (ora / 'core/src/lib.rs', [], '2021', 'rlib', [], {}), 'ee_oracle': (ora / 'src/lib.rs', ['ee_core'], '2021', 'rlib', ['--cfg', 'feature="library"', '-Ccodegen-units=8'], s.env),
             'vu1core': (V / 'core/lib.rs', ['ee_core', 'ee_oracle'], '2024', 'rlib', x3, s.env)}
        head = ('#![allow(warnings)]\nuse vu1core::gsfull::vu1aot::{mat16, mat17, Exec, NOMAC};\n'
                'use std::arch::x86_64::*;\n')
        ids = [int(x) for x in re.findall(r'Native \{ id: (\d+)', (gs / 'vu1aot_gen_r3.rs').read_text(encoding='utf-8'))]
        for i in ids:
            t = (gs / ('vu1_r3_prog%d.rs' % i)).read_text(encoding='utf-8')
            put(V / ('p%d.rs' % i), head + re.search(r'(?m)^use crate::(gsfull::vu1::.*\n)', t).expand(r'use vu1core::\1') + macros + t[t.index('pub(crate) static CODE'):].replace('pub(crate) ', 'pub '))
            p['vu1p%d' % i] = (V / ('p%d.rs' % i), ['vu1core', 'ee_core', 'ee_oracle'], '2024', 'rlib', [], {})
        s.base, s.ids = p, ids
        t = (s.T / 'rac-rs/crates/game_lib/src/lib.rs').read_text(encoding='utf-8'); i = t.index('pub mod gsfull {'); j = t.index('\n}\n', i) + 3; assert t.count('gsfull::vu1aot::offer()') == 1
        row = '    gsfull::vu1aot::Native { id: %d, code: &vu1p%d::CODE, run: vu1p%d::run },\n'

        def lib(ids):
            return (t[:i] + 'use vu1core::gsfull;\nstatic VU1: &[gsfull::vu1aot::Native] = &[\n%s];\n' % ''.join(row % (k, k, k) for k in ids)
                    + t[j:].replace('gsfull::vu1aot::offer()', '(VU1.as_ptr().cast::<u8>(), VU1.len())'))
        put(s.W / 'lib_main.rs', lib(ids)); put(s.W / 'lib_map.rs', lib([]))

    def building(s):
        """One for all libraries, so it begins the pieces of the next ones while the last pieces of this one are at work. How many compilers really run follows the free memory, all the time."""
        s.builder = s.builder or B.Builder(s.tc, s.W / 'out', 3, jobs=s.a.jobs or max(1, os.cpu_count() or 2), stop=s.stopped, polite=not s.a.jobs, root=s.root); return s.builder

    def library(s, gen, groups, main, dll, sid):
        parts, top = B.gen_parts(gen, s.T / 'runtime/oracle/core', None, groups)
        parts = {**s.base, **parts} if main else {**{k: s.base[k] for k in ('ee_core', 'ee_oracle', 'vu1core')}, **parts}
        fac = s.W / ('facade_%s.rs' % ('main' if main else 'map')); put(fac, 'pub use ee_oracle;\npub fn register() {\n%s}\n' % ''.join('    ee_oracle::rec::register(%s::FNS);\n' % c for c in top))
        parts['ee_game_rc3'] = (fac, ['ee_oracle', 'ee_core', *top], '2021', 'rlib', [], {})
        parts['rac3_game'] = (s.W / ('lib_main.rs' if main else 'lib_map.rs'), ['ee_core', 'ee_oracle', 'ee_game_rc3', 'vu1core', *(['vu1p%d' % i for i in s.ids] if main else [])], '2024', 'cdylib',
                              ['--cfg', 'feature="only-rc3"'], s.env)
        n = int(next(g for g in groups if g.startswith('r3l'))[3:]); last = [-1]

        def said(x):   # @now MAP PERCENT: the pieces of the library being made that are finished
            d, t = map(int, x.split()[1].split('/'))
            if main:
                step(sid, d, t, '%s seconds' % x.split()[2])
            if 100 * d // t != last[0]:
                last[0] = 100 * d // t; say('@now %02d %d' % (n, last[0]))
        b = s.building(); b.build(parts, said, not main or bool(s.a.jobs))
        stat, b.stat = b.stat, {}
        for n, x in sorted(stat.items(), key=lambda x: -x[1][0])[:8]:
            say('part %-16s %4.0f s, compiler %4.0f s, %.2f GB' % (n, *x))
        s.take(b.out / 'rac3_game.dll', dll)

    def take(s, made, dll):
        """A new library: on the disk, opened and compared as the game will do it, and only then in the place of the old one."""
        dll.parent.mkdir(parents=True, exist_ok=True); tmp = dll.with_suffix('.new'); shutil.copyfile(made, tmp)
        with open(tmp, 'r+b') as f:
            os.fsync(f.fileno())
        sum_, fit, why = s.look([tmp])[tmp]
        if fit is None and not why.startswith(CRASH):   # the finished library and its marks stay: the next start only looks again
            raise Fail('Windows did not let the installer check a finished file of the game (%s). Please start the installation again, it goes on from here.' % why)
        if not fit:
            made.with_suffix('.key').unlink(missing_ok=True)   # linked again the next time
            raise Fail('The game files made from your disc do not fit this version of the game (%s). Please start the installation again.' % why, work=True)
        place(tmp, dll)
        try:   # the same file under its name: not opened and read a second time
            q = dll.stat(); s.seen[str(dll), q.st_size, q.st_mtime_ns] = sum_, fit, why, True
        except OSError:   # looked at again
            pass
        bring_back(dll.parent)

    def stopped(s):   # the level tool gave up: no use in compiling on
        return bool(s.lv and s.lv.rc)

    def wanted(s, left):
        try:
            n = int((s.root / 'data/ready/wanted.txt').read_text().strip()[:2])
        except (OSError, ValueError):
            return left[0]
        return n if n in left else left[0]

    def owed(s):
        """Is there work for the level tool? A file of its lists (data/fill/*.files) still waits for its values from the disc (NAME.part), or is there in no form at all (deleted by hand
        or by a virus scanner). A .part that no list names is nobody's and holds nothing up. Without the lists only a .part can be seen. Folders with a dot in front are the launcher's."""
        d = str(s.root / 'data'); here = set()
        for r, dirs, names in os.walk(d):
            if r == d:
                dirs[:] = [x for x in dirs if not x.startswith('.')]
            q = r[len(d):].replace('\\', '/').lstrip('/').lower(); here.update((q + '/' + n.lower()) if q else n.lower() for n in names)
        lists = list((s.root / 'data/fill').glob('*.files'))
        if not lists:
            return any(n.endswith('.part') for n in here)
        for f in lists:
            for l in f.read_text(encoding='utf-8', errors='replace').splitlines():
                n = l.partition('\t')[2].strip().replace('\\', '/').lower()
                if n and (n + '.part' in here or n not in here and n + '.rz' not in here):
                    return True
        return False

    def finished(s, code):
        """Every pack is unpacked, every file of the levels is there with its values from the disc, and all libraries fit."""
        return (s.gen / 'packs_done.txt').is_file() and not s.owed() and code()

    def open_gate(s):
        """Everything is there, no map has to wait: data/ready leaves the game's sight in one step, so the game never sees it without its marks."""
        d = s.root / 'data'; r = d / 'ready'
        for n in range(20):
            for g in d.glob('ready.gone*'):
                if re.fullmatch(r'ready\.gone\d{19}', g.name):   # ours or the launcher's
                    shutil.rmtree(g, ignore_errors=True)
            if not r.exists():
                return
            try:
                g = d / ('ready.gone%d' % time.time_ns()); os.rename(r, g); shutil.rmtree(g, ignore_errors=True); return
            except OSError:   # somebody has a file in it open, mostly for a moment only
                time.sleep(0.25)
        try:
            for l in range(64):   # as many as the launcher knows
                (r / ('%02d' % l)).touch()
        except OSError:
            if r.exists():
                raise
        say('data/ready is still there: a file in it is in use. Every map has its mark, so the game does not wait')

    def differs(s, o):
        """Everything gamelib.rs adopt() compares: what of this offer the game would refuse ('' = it takes it)."""
        w = s.want or {'disc': 6}; w = dict(w, sources=int.from_bytes(s.mark, 'little')); bad = [k for k in ('abi', 'disc', 'rustc', 'shape', 'sources', 'vu1') if k in w and o[k] != w[k]]
        if not s.want:   # an older package: the texts and marks must stand in the exe
            bad += [k for k, b in (('rustc', o['rustc'].encode('latin-1')), ('vu1', o['vu1'].to_bytes(8, 'little'))) if not b or not s.in_exe(b)]
        return ', '.join(bad)

    def look(s, files):
        """file -> (SHA-256 or None, answer, reason). The answer: True = the game of this package takes it, False = it does not, None = it could not be found out now
        (a scanner holds it, no memory, the looking process ended or took too long). Asked three times before it is None. A file that is not there is not in the result."""
        now, out = {}, {}
        for p in files:
            try:
                t = p.stat(); now[p] = str(p), t.st_size, t.st_mtime_ns
            except FileNotFoundError:
                pass
            except OSError as e:
                out[p] = None, None, str(e)
        late = 0
        for wait in (1, 3, 0):
            ask = [p for p, k in now.items() if k not in s.seen or not s.seen[k][3]]; said = []
            while len(said) < len(ask):
                rest = ask[len(said):]; end = 'Windows did not start the check'; text = b''
                if late > 3:
                    said += [{'error': 'the check takes too long'}] * len(rest); break
                try:
                    q = sp.run([sys.executable, '-I', '-X', 'utf8', '-B', str(HERE / 'install.py'), '@offer', *map(str, rest)], stdin=sp.DEVNULL, stdout=sp.PIPE, stderr=sp.DEVNULL, timeout=120, creationflags=sp.CREATE_NO_WINDOW)
                    text = q.stdout; end = CRASH + ' (%#x)' % (q.returncode & 0xffffffff) if q.returncode & 0xc0000000 == 0xc0000000 or q.returncode & 0xffffffff == 0x80000003 else 'the check ended with %d' % q.returncode
                except sp.TimeoutExpired as e:
                    text = e.stdout or b''; late += 1; end = 'the check takes too long'
                except OSError as e:
                    end = str(e)
                got = [json.loads(l) for l in text.splitlines(True) if l.endswith(b'\n')]; said += got
                if len(got) < len(rest):   # this one took the whole process down
                    said.append({'error': end})
            for p, o in zip(ask, said):
                bad = s.differs(o['offer']) if 'offer' in o else ''; fit = None if 'error' in o else 'no' not in o and not bad; sum_ = None
                try:
                    with open(p, 'rb') as f:
                        sum_ = hashlib.file_digest(f, 'sha256').hexdigest()
                except OSError as e:
                    o = {'error': str(e)}; fit = None
                s.seen[now[p]] = sum_, fit, o.get('error') or o.get('no') or (bad and 'another ' + bad), fit is not None or not wait   # after the third time it is not asked again in this run
            if all(s.seen[now[p]][3] for p in ask):
                break
            time.sleep(wait)
        out.update((p, s.seen[k][:3]) for p, k in now.items())
        for p, (_, fit, why) in out.items():
            if not fit and (p, why) not in s.told:
                s.told.add((p, why)); say('%s: %s: %s' % (p.name, 'does not fit this game' if fit is False else 'could not be checked', why))
        return out

    def judge(s, l, p, made):
        """Is this the finished library of map l: made from these inputs, unchanged since then, and one the game takes? False: it has to be made. None: it could not be
        checked, and no note says that these very bytes were checked before; that is no reason to make it again."""
        if made.get(str(l)) != s.key(l) or not there(p):
            return False
        sum_, fit, why = s.look([p]).get(p, (None, False, '')); note = made['sums'].get(str(l))   # no note: noted by a version up to 0.5.0
        if fit is False or note and sum_ and note != sum_:
            return False
        if fit is None and note and note == sum_:
            return True
        return False if fit is None and not note and why.startswith(CRASH) else fit

    def exe_fits(s):
        w = s.want
        if w and int(w['sources']) != int.from_bytes(s.mark, 'little') or not s.in_exe(s.mark, *([w['rustc'].encode(), w['vu1'].to_bytes(8, 'little')] if w else [])):   # no library made from these sources could ever start this game
            raise Fail('The files of the game do not belong together. Please download the game again.', 'check')

    def levels_ok(s):
        if s.stopped():
            raise Fail('' if s.lv.said else 'The levels could not be finished with the values of your disc.', 'levels')

    def key(s, l):
        """What a finished library was made from: its list, the tools, the interface. Another one = made again. 0 = all further maps together."""
        if l in s.keys:
            return s.keys[l]
        h = hashlib.sha256((SHA1 + s.tcid).encode()); b = (HERE / 'rc3_fn_bounds.tsv').read_bytes()
        if hashlib.sha256(b).hexdigest() != BOUNDS:
            h.update(b'rc3_fn_bounds.tsv' + b)
        for f in [*([s.hot / ('%02d.txt' % l)] if l else sorted(s.hot.glob('*.txt'))), s.hot / 'boot.txt', *sorted(p for p in HERE.glob('*.py') if p.name != 'install.py' and (l == FIRST or p.name != 'gen_vu.py')), *(sorted((HERE / 'vu').rglob('*.*')) if l == FIRST else []), *sorted(p for p in s.src.rglob('*') if p.is_file())]:
            if f.is_file():
                h.update(f.name.encode() + (WORD[f.name].encode() if f.parent == HERE and f.name in WORD else f.read_bytes()))
        s.keys[l] = KNOWN.get(h.hexdigest(), h.hexdigest()); return s.keys[l]

    def run(s):
        a = s.a; t0 = time.time(); clock = lambda w: say('time %-16s %.0f s' % (w, time.time() - t0)); maps = [int(x) for x in a.maps.split(',')] if a.maps else STORY; need = 6 << 30
        s.maps = maps; lib = lambda l: s.gen / lib_name(l); notes = s.gen / 'rac3_game.json'; main = lib(FIRST); bring_back(s.gen); made = {'sums': {}} if a.regenerate else read_notes(notes)

        def ok(l):
            return s.judge(l, lib(l), made) is not False
        exe = HERE / 'levels.exe'
        if not exe.is_file():   # it alone finishes the levels and lets the game go past the marks in data/ready
            raise Fail('The download is not complete (tools\\levels.exe is missing). Please install again.', 'check')
        say('@need %d' % need)
        if shutil.disk_usage(s.root).free < max(1 << 30, need - s.used()) and not s.finished(lambda: all(map(ok, maps))):   # a finished game needs no more room
            raise Fail('There is not enough free space on this drive: %d GB are needed.' % (need >> 30), 'check')
        step('check', 0, 1); s.exe_fits(); s.disc()
        s.look([lib(l) for l in maps])   # all in one go
        for d in DATA:   # with data/ready there the game waits for the mark of each map: not made again when everything is finished (after an update)
            if d != 'ready' or not s.finished(lambda: all(map(ok, maps))):
                (s.root / 'data' / d).mkdir(parents=True, exist_ok=True)
        for f in (HERE / 'look').glob('*.*'):   # the shader texts are our program, not a pack
            put(s.root / 'data/studio_weather' / f.name, f.read_bytes())
        say('@done check'); clock('disc')
        if a.regenerate:
            shutil.rmtree(s.W, ignore_errors=True); s.W.mkdir(parents=True, exist_ok=True); s.older = any(s.W.iterdir())
        step('tools', 0, 1)
        if a.regenerate or not all(map(ok, maps)):   # it goes when everything is made, and is unpacked again (5 s) when something has to be made
            s.compiler()
        say('@done tools'); clock('compiler')

        def note(l):
            made[str(l)] = s.key(l); sum_, fit, _ = s.look([lib(l)])[lib(l)]
            if fit:   # only the sum of a file that was checked vouches for it later
                made['sums'][str(l)] = sum_
            put(notes, json.dumps(dict(made, disc=SHA1), indent=1), True)

        def ready(l):
            if s.look([lib(l)]).get(lib(l), (0, False))[1] is False:   # never noted as finished
                raise Fail('A finished file of the game was changed by another program. Please start the installation again.')
            note(l); say('@map %02d game' % l); clock('map %02d' % l)

        if s.finished(lambda: True):
            lv = s.lv = NoLevels()
        else:   # it makes plain files: there will be something to pack again
            (s.gen / 'tidy.done').unlink(missing_ok=True); lv = s.lv = Levels(exe, s.iso, s.root); lv.start(); Blank(lv, s.root / 'data')
            if s.packs():
                s.along = Along(lv, s.tidy, s.root)

        def go():   # the game can start: code and data of the first map are there
            lv.first.wait()
            if not lv.rc:
                say('@@ready')
        while True:
            try:
                s.make(ok, note, ready, go, clock); break
            except (Fail, B.Broken, ValueError, LookupError, AttributeError, OSError) as e:
                if not s.older or s.stopped() or not damage(e) or not Path(s.iso).is_file() or shutil.disk_usage(s.root).free < 300 << 20:
                    s.halt()   # nobody waits for what they make
                    raise
                say('%s: %s' % (type(e).__name__, e)); say('work of an earlier run was used and may be damaged: it is thrown away once, finished planets stay'); s.anew(e)
        say('@done game'); s.go.join(); lv.join()
        s.levels_ok()
        if (s.gen / 'packs_done.txt').is_file():   # the level tool ended well, so every file it knows is finished; the launcher takes the folder away too, but the setup also runs without one
            s.open_gate()
        if not a.keep_work:
            shutil.rmtree(s.W, ignore_errors=True)
            if s.tc == s.gen / 'compiler':   # not one that was lent
                try:   # without its mark it is never taken for a whole one; with the mark it has to be whole
                    (s.tc / 'complete.txt').unlink(missing_ok=True); shutil.rmtree(s.tc, ignore_errors=True)
                except OSError as e:
                    say('the compiler stays: %s' % e)
        clock('all'); say('@@built')   # setup.ps1 notes the version now: from here on the game counts as installed, whatever happens to the packing
        # a launcher up to 0.6.0 takes a packed file for a missing one: without the word of a newer one everything stays plain, and that one packs later (tidy.done is missing)
        if s.packs() and (s.gen / 'packs_done.txt').is_file():
            if s.along:   # one packer at a time; what it was at is packed by the last pass, which the launcher shows
                s.along.end()
            s.tidy(); clock('packed')

    def packs(s):
        return s.a.pack or os.environ.get('RAC_LAUNCHER_KNOWS_RZ') == '1'

    def tidy(s, along=None):
        """The game is installed and can be played: the picture and model files get their smaller form (rac3-play.exe --tidy under a name of its own, so it does not count as
        the running game). At idle priority; it stops while somebody plays (tidy.pause, our own file) and goes on afterwards. tidy.stop belongs to whoever made it (the
        launcher, when it needs the files): never deleted here, it ends the packing. No fault here is one of the installation: the game reads both forms, tidy.done is
        missing until everything is packed, and the launcher takes it up later. along: a pass while levels are still coming (Along); it ends with the installer, the
        launcher hears nothing of it, and tidy.done goes again: there is more to pack."""
        exe = s.gen / 'rac3-tidy.exe'; stop = s.gen / 'tidy.stop'; pause = s.gen / 'tidy.pause'; rc = 3; ours = True; p = None

        def wait():   # somebody plays. With little room left the next levels need it more than the game needs the quiet: then on a few processors only
            return B.user(s.root) == 'game' and not (along and along.short())
        try:
            exe.unlink(missing_ok=True)
            try:
                os.link(s.exe, exe)
            except OSError:
                shutil.copyfile(s.exe, exe)
            while rc == 3 and ours:
                ours = False
                while wait() and not stop.exists() and not (along and along.group.over):
                    if along:   # the player waits for the next levels: only the packing rests now
                        along.hold(False)
                    time.sleep(3)
                if stop.exists() or along and along.group.over:
                    break
                p = sp.Popen([str(exe), '--tidy', str(s.root)], stdin=sp.DEVNULL, stdout=sp.PIPE, stderr=sp.STDOUT, text=True, encoding='utf-8', errors='replace', creationflags=sp.CREATE_NO_WINDOW | sp.IDLE_PRIORITY_CLASS)
                if along:
                    along.group.adopt(p)
                t = threading.Thread(target=lambda: [say(l.rstrip()) for l in p.stdout if not (along and l.startswith('@'))], daemon=True); t.start()
                while p.poll() is None:
                    if wait():   # again and again: the packer clears an old one away when it starts
                        ours = True; pause.touch()
                    elif along:
                        along.beside(p)
                    time.sleep(0.5)
                t.join(); rc = p.returncode
                pause.unlink(missing_ok=True)
            if along:
                (s.gen / 'tidy.done').unlink(missing_ok=True)
            else:
                say('@done tidy' if rc == 0 else 'packing ended with %s, the rest is packed later' % rc)
        except Exception as e:
            say('packing ended early, the rest is packed later: %s' % str(e).replace('@', ' '))
        finally:
            for f in (exe, pause):
                try:
                    if p is None or p.poll() is not None:
                        f.unlink(missing_ok=True)
                except OSError:
                    pass

    def used(s):
        """What this installation has already taken of the room it needs."""
        n = 0
        for d in (s.W, s.tc if s.tc.parent == s.gen else None, s.gen / 'compiler.new'):
            for p, _, fs in os.walk(d) if d else ():
                for f in fs:
                    try:
                        n += os.path.getsize(os.path.join(p, f))
                    except OSError:
                        pass
        return n

    def halt(s):
        if s.reader:
            s.reader.end()
        if s.builder:
            s.builder.end()
        s.reader = s.builder = None

    def anew(s, e):
        """Ends all compilers and begins with an empty generated/work and a compiler unpacked again. The marks go first, in one step: what is left of a removal is never taken for finished."""
        s.halt(); s.older = False; gone = s.gen / 'work.gone'
        for n in range(20):
            shutil.rmtree(gone, ignore_errors=True)
            try:
                os.rename(s.W, gone); break
            except OSError:   # a scanner or a compiler that is just ending has a file open
                time.sleep(0.5)
        else:
            raise e
        shutil.rmtree(gone, ignore_errors=True); s.W.mkdir(parents=True)
        if s.tc != s.gen / 'compiler':   # an update that borrowed the compiler of the installed game: that one is only read
            s.tc = s.gen / 'compiler'
        (s.tc / 'complete.txt').unlink(missing_ok=True); s.compiler()

    def offered(s, gen, maps):
        """The pieces of these maps may be begun while other libraries are at work."""
        for l in maps:
            s.building().offer(B.gen_parts(gen, s.T / 'runtime/oracle/core', None, {'r3l%d' % l})[0])

    def make(s, ok, note, ready, go, clock):
        """Every library that is not finished: reads the code from the disc, compiles, links, puts in place. May be begun again."""
        maps = s.maps; lib = lambda l: s.gen / lib_name(l); main = lib(FIRST); left = [l for l in maps if l != FIRST]
        quick = next(iter(left), None); rest = left[1:]; owed = [l for l in left if not ok(l)]; q = s.W / ('next_' + s.key(quick)[:12] if quick else 'next'); want = s.key(0) + ' %s' % sorted(rest)
        for f in s.src.rglob('*'):
            if f.is_file():
                put(s.T / f.relative_to(s.src), f.read_bytes())
        first = s.W / ('first_' + s.key(FIRST)[:12]); g = s.W / 'maps'

        def read_quick(group):   # the second planet alone, as the first one: a player needs it long before the others, and reading and sharing all of them takes longer
            if quick in owed:
                s.generate(q, [quick], False, group, False); clock('next map read'); s.offered(q, [quick])

        def read_rest(group):
            if any(l != quick for l in owed):
                if not (g / 'state/key').exists() or (g / 'state/key').read_text() != want:
                    shutil.rmtree(g, ignore_errors=True); s.generate(g, rest, True, group); (g / 'state/key').write_text(want)
                clock('maps read'); s.offered(g, [l for l in owed if l != quick])
        for d in [s.W / 'first', s.W / 'vu', *s.W.glob('first_*'), *s.W.glob('vu_*')]:   # read with other tools or lists by a run that was stopped
            if d not in (first, s.vu):
                shutil.rmtree(d, ignore_errors=True)
        if not ok(FIRST):
            step('game', 0, 100); vu = []
            c = [sys.executable, '-I', '-X', 'utf8', '-B', str(HERE / 'gen_vu.py'), s.iso, str(s.vu)]
            th = threading.Thread(target=lambda: vu.append(sp.run(c, capture_output=True, text=True, creationflags=sp.CREATE_NO_WINDOW))); th.start()
            try:
                s.generate(first, [FIRST], False)
            finally:
                th.join()
            if vu[0].returncode:
                t = vu[0].stdout + vu[0].stderr; say(t); raise Fail('The graphics code on your disc image could not be read.', work=not PC.search(t))
            s.shared_source(); clock('code read'); s.building(); s.reader = Reader([('quick', read_quick), ('rest', read_rest)], s.root); s.library(first, {'r3boot', 'r3booth', 'r3l%d' % FIRST}, True, main, 'game'); ready(FIRST)
        else:
            note(FIRST); say('@map %02d game' % FIRST)
        if not s.go:
            s.go = threading.Thread(target=go); s.go.start()   # setup.ps1 answers with play.cfg and @ready play
        for l in list(left):
            if ok(l):
                left.remove(l); note(l); say('@map %02d game' % l)
        if left:
            n = len(left); step('game', 0, n + 1)
            if not s.reader:
                if not (s.vu / 'vu/complete').exists():
                    py('graphics code', HERE / 'gen_vu.py', s.iso, s.vu)
                s.shared_source(); s.building(); s.reader = Reader([('quick', read_quick), ('rest', read_rest)], s.root)
            if quick in left:
                s.reader.wait('quick', s.stopped); left.remove(quick); s.library(q, {'r3l%d' % quick}, False, lib(quick), 'game'); ready(quick); step('game', n + 1 - len(left), n + 1)
            s.reader.wait('rest', s.stopped)
            while left:
                l = s.wanted(left); left.remove(l); s.library(g, {'r3l%d' % l}, False, lib(l), 'game'); ready(l); step('game', n + 1 - len(left), n + 1)
            s.builder.close(); s.reader.join()


def main():
    if sys.argv[1:2] == ['@offer']:
        return tell(sys.argv[2:])
    ap = argparse.ArgumentParser(); ap.add_argument('root'); ap.add_argument('iso'); ap.add_argument('--skip-hash', action='store_true'); ap.add_argument('--regenerate', action='store_true')
    ap.add_argument('--maps', default=''); ap.add_argument('--jobs', type=int, default=0); ap.add_argument('--keep-work', action='store_true'); ap.add_argument('--pack', action='store_true'); a = ap.parse_args()
    i = None
    try:
        i = Install(a)
        try:
            i.run()
        except B.Stopped:
            i.levels_ok()
    except Fail as e:
        if str(e):   # empty: the tool that failed has said it already
            say('@fail %s %s' % (e.where, e))
        sys.exit(1)
    except SystemExit as e:
        if e.code:
            say('\n'.join('  ' + x for x in str(e.code)[-3000:].splitlines() if x.strip())); say('@fail game The game files could not be made from the disc. The log says why.')
        sys.exit(1 if e.code else 0)
    except OSError as e:
        say('@fail game Windows reports a problem with a file: %s' % e); sys.exit(1)
    except Exception:
        say(traceback.format_exc()[-3000:].replace('@', ' ')); say('@fail game The game files could not be made from the disc. The log says why.'); sys.exit(1)
    finally:
        if i and i.reader:
            i.reader.end()
        if i and i.along and i.along.is_alive():
            i.along.end()
        if i and i.lv and i.lv.p.poll() is None:   # nobody waits for it any more
            i.lv.p.kill()


if __name__ == '__main__':
    main()
