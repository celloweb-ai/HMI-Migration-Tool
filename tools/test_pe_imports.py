from pathlib import Path
import struct
import tempfile
import unittest
from pe_imports import pe_imports


def fixture(magic=0x20b):
    data=bytearray(0x8000);data[:2]=b'MZ';struct.pack_into('<I',data,0x3c,0x80)
    data[0x80:0x84]=b'PE\0\0';struct.pack_into('<H',data,0x86,3)
    size=0xf0 if magic==0x20b else 0xe0
    struct.pack_into('<H',data,0x94,size);struct.pack_into('<H',data,0x98,magic)
    struct.pack_into('<I',data,0x98+60,0x400)
    directory=112 if magic==0x20b else 96
    struct.pack_into('<I',data,0x98+directory-4,16)
    struct.pack_into('<II',data,0x98+directory+8,0x3000,40)
    for i,(address,length,pointer) in enumerate([(0x1000,0x200,0x400),(0x2000,0x200,0x6000),(0x3000,0x400,0x6400)]):
        struct.pack_into('<IIII',data,0x98+size+40*i+8,length,address,length,pointer)
    struct.pack_into('<IIIII',data,0x6400,0x3100,0,0,0x3080,0x3120)
    name=b'missing_hmi_runtime.dll\0';data[0x6480:0x6480+len(name)]=name
    return data


class PEImportsTest(unittest.TestCase):
    def parse(self, data):
        with tempfile.TemporaryDirectory() as temporary:
            path=Path(temporary)/'layout.exe';path.write_bytes(data);return pe_imports(path)

    def test_disjoint_raw_offsets_do_not_hide_dependency_in_pe32_or_pe64(self):
        for magic in (0x10b,0x20b):
            with self.subTest(magic=magic):
                self.assertEqual(self.parse(fixture(magic)),['missing_hmi_runtime.dll'])

    def test_unbacked_virtual_tail_and_unterminated_directory_are_rejected(self):
        data=fixture();struct.pack_into('<I',data,0x98+0xf0+2*40+8,0x1000)
        struct.pack_into('<I',data,0x6400+12,0x3500)
        with self.assertRaisesRegex(ValueError,'RVA'):self.parse(data)
        data=fixture();struct.pack_into('<I',data,0x98+124,20)
        with self.assertRaisesRegex(ValueError,'Unterminated'):self.parse(data)

    def test_truncated_headers_and_missing_signatures_fail_closed(self):
        for data in (b'',b'MZ',fixture()[:256]):
            with self.subTest(length=len(data)),self.assertRaises(ValueError):self.parse(data)
