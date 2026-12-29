import struct
import unittest

from verify_windows_pe import InvalidPE, verify_pe


def pe_fixture(reloc_type=10, target_page=0x1000, flags=0x60):
    """Minimal synthetic x64 PE with executable text and an actual base-reloc directory."""
    data = bytearray(0x800)
    def put(fmt, offset, *values):
        struct.pack_into('<' + fmt, data, offset, *values)
    data[:2] = b'MZ'
    put('I', 0x3c, 0x80)
    data[0x80:0x84] = b'PE\0\0'
    put('HHIIIHH', 0x84, 0x8664, 2, 0, 0, 0, 0xf0, 0x22)
    opt = 0x98
    put('H', opt, 0x20b)
    put('I', opt + 56, 0x3000)
    put('H', opt + 70, flags)
    put('I', opt + 108, 16)
    put('II', opt + 112 + 40, 0x2000, 12)
    sections = opt + 0xf0
    data[sections:sections+8] = b'.text\0\0\0'
    put('IIII', sections + 8, 0x200, 0x1000, 0x200, 0x400)
    put('I', sections + 36, 0x60000020)
    section = sections + 40
    data[section:section+8] = b'.reloc\0\0'
    put('IIII', section + 8, 0x200, 0x2000, 0x200, 0x600)
    put('I', section + 36, 0x42000040)
    put('IIHH', 0x600, target_page, 12, (reloc_type << 12) | 3, 0)
    return data


class VerifyWindowsPE(unittest.TestCase):
    def test_valid_dir64_and_aslr(self):
        self.assertEqual(verify_pe(pe_fixture()), (1, 0))

    def test_tls_displacement_must_not_have_highlow_base_fixup(self):
        with self.assertRaisesRegex(InvalidPE, 'HIGHLOW.*executable sections.*0x1003'):
            verify_pe(pe_fixture(reloc_type=3))

    def test_missing_dynamic_base_or_high_entropy_is_rejected(self):
        for flags in (0, 0x20, 0x40):
            with self.subTest(flags=flags), self.assertRaisesRegex(InvalidPE, 'ASLR'):
                verify_pe(pe_fixture(flags=flags))

    def test_stripped_or_empty_relocations_are_rejected(self):
        data = pe_fixture()
        struct.pack_into('<H', data, 0x84 + 18, 0x23)
        with self.assertRaisesRegex(InvalidPE, 'stripped'):
            verify_pe(data)
        data = pe_fixture(reloc_type=0)
        with self.assertRaisesRegex(InvalidPE, 'no DIR64'):
            verify_pe(data)

    def test_truncated_or_invalid_blocks_fail_closed(self):
        data = pe_fixture()
        with self.assertRaises(InvalidPE):
            verify_pe(data[:0x604])
        struct.pack_into('<I', data, 0x604, 0)
        with self.assertRaisesRegex(InvalidPE, 'block'):
            verify_pe(data)

    def test_outside_image_relocation_is_rejected(self):
        with self.assertRaisesRegex(InvalidPE, 'Invalid relocation target'):
            verify_pe(pe_fixture(target_page=0x3000))


if __name__ == '__main__':
    unittest.main()
