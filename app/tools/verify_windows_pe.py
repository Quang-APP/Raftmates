#!/usr/bin/env python3
"""Fail a Windows x64 release if its image-base relocations can corrupt native TLS.

A GNU linker used for Raftmates 1.8.2 emitted IMAGE_REL_BASED_HIGHLOW
fixups for section-relative TLS displacements in executable code. ASLR then
modified those displacements at load time, causing a startup access violation.
A supported x64 executable must use DIR64 for absolute addresses, not HIGHLOW
for 32-bit offsets in code. Keep ASLR and its relocation table enabled.
"""
import argparse
import hashlib
import pathlib
import struct


class InvalidPE(ValueError):
    """A malformed PE or a binary unsafe for this x64 release."""


def verify_pe(data: bytes) -> tuple[int, int]:
    def read(fmt: str, offset: int):
        if offset < 0 or offset + struct.calcsize(fmt) > len(data):
            raise InvalidPE('Truncated PE')
        return struct.unpack_from(fmt, data, offset)

    if data[:2] != b'MZ':
        raise InvalidPE('Not an MZ executable')
    pe, = read('<I', 0x3C)
    if data[pe:pe + 4] != b'PE\0\0':
        raise InvalidPE('Not a PE executable')
    machine, sections, _, _, _, optional_size, coff_flags = read('<HHIIIHH', pe + 4)
    optional = pe + 24
    if machine != 0x8664 or read('<H', optional)[0] != 0x20B:
        raise InvalidPE('Expected PE32+ x86-64')
    if not 0 < sections <= 96 or optional_size < 160:
        raise InvalidPE('Invalid section count or optional header')
    if coff_flags & 1:
        raise InvalidPE('Image base relocations are stripped')
    dll_flags, = read('<H', optional + 70)
    if dll_flags & 0x60 != 0x60:  # HIGH_ENTROPY_VA | DYNAMIC_BASE
        raise InvalidPE('High-entropy ASLR is not enabled')
    image_size, = read('<I', optional + 56)
    directories, = read('<I', optional + 108)
    if directories <= 5:
        raise InvalidPE('No image-base relocation directory')
    reloc_rva, reloc_size = read('<II', optional + 112 + 5 * 8)
    if not reloc_rva or reloc_size < 8 or reloc_rva + reloc_size > image_size:
        raise InvalidPE('Missing or invalid image-base relocation table')
    spans = []
    for i in range(sections):
        section = optional + optional_size + i * 40
        virtual_size, rva, raw_size, raw_offset = read('<IIII', section + 8)
        flags, = read('<I', section + 36)
        size = max(virtual_size, raw_size)
        if rva + size > image_size or raw_offset + raw_size > len(data):
            raise InvalidPE('Invalid section extent')
        spans.append((rva, size, raw_offset, raw_size, bool(flags & 0x20000000)))
    locations = [(raw + reloc_rva - rva) for rva, _, raw, raw_size, _ in spans
                 if rva <= reloc_rva and reloc_rva + reloc_size <= rva + raw_size]
    if len(locations) != 1:
        raise InvalidPE('Relocation directory is not contained in one raw section')
    pos = locations[0]
    end = pos + reloc_size
    bad = []
    dir64 = 0
    highlow = 0
    while pos < end:
        page, block = read('<II', pos)
        if page % 4096 or block < 8 or block % 4 or pos + block > end:
            raise InvalidPE('Invalid image-base relocation block')
        for offset in range(pos + 8, pos + block, 2):
            entry, = read('<H', offset)
            kind = entry >> 12
            rva = page + (entry & 0xFFF)
            if kind == 0:  # ABSOLUTE padding
                continue
            if kind not in (3, 10):
                raise InvalidPE(f'Unexpected x64 image-base relocation type {kind}')
            width = 4 if kind == 3 else 8
            targets = [executable for start, size, _, _, executable in spans
                       if start <= rva and rva + width <= start + size]
            if len(targets) != 1:
                raise InvalidPE(f'Invalid relocation target RVA 0x{rva:x}')
            if kind == 10:  # DIR64, the x64 absolute address relocation
                dir64 += 1
            else:  # HIGHLOW is not safe for TLS-relative 32-bit offsets in x64 code.
                highlow += 1
                if targets[0]:
                    bad.append(rva)
        pos += block
    if bad:
        examples = ', '.join(f'0x{rva:x}' for rva in bad[:12])
        raise InvalidPE(f'{len(bad)} HIGHLOW base relocations in executable sections (e.g. {examples}); unsafe under ASLR')
    if not dir64:
        raise InvalidPE('Relocation table has no DIR64 entries')
    return dir64, highlow


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('exe', type=pathlib.Path)
    parser.add_argument('--sha256-file', type=pathlib.Path,
                        help='Write the validated executable SHA-256 for installer verification')
    args = parser.parse_args()
    try:
        data = args.exe.read_bytes()
        dir64, highlow = verify_pe(data)
        digest = hashlib.sha256(data).hexdigest()
        if args.sha256_file:
            args.sha256_file.write_text(digest + '\n', encoding='ascii')
    except (OSError, InvalidPE) as e:
        parser.exit(1, f'Unsafe Windows executable: {e}\n')
    print(f'Windows PE verified: ASLR enabled, {dir64} DIR64 relocations; '
          f'{highlow} HIGHLOW relocations outside executable sections; SHA256 {digest}')


if __name__ == '__main__':
    main()
