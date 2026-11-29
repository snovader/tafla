"""Patches a copy of this branch's runtime into a variant of its buffer's
growth, for setup.sh:

    python3 variants.py <package directory> grow2|appendgrow|roomfields|javagrowth|javagrowth2|keephalf|keep<bytes>
"""
import sys

directory, variant = sys.argv[1], sys.argv[2]


def patch(name, old, new):
    path = f'{directory}/{name}'
    source = open(path).read()
    if old not in source:
        sys.exit(f'{variant}: no match in {name}')
    open(path, 'w').write(source.replace(old, new, 1))


if variant == 'grow2':
    # The buffer grows twofold at every size, rather than fourfold below 64 KiB
    patch('builder_buffer.go', 'return max(4*capacity, firstCapacity)', 'return max(2*capacity, firstCapacity)')
elif variant == 'roomfields':
    # New bytes start with room for 64 bytes a field after the header, rather
    # than for at least 256 bytes, which the first growth applies too
    patch('table_builder.go', 'return max(firstCapacity, int(uint64(header)+room))', 'return int(uint64(header) + room)')
    patch('builder_buffer.go', 'return max(4*capacity, firstCapacity)', 'return 4 * capacity')
elif variant == 'appendgrow':
    # A value that doesn't fit is appended, so that growing the buffer, as
    # append grows a slice, doesn't zero the bytes that the value fills
    patch('table_builder.go', '''	buffer, at := b.reserve(int(length) - position)
	at = b.startCounted(buffer, at, position, padding, count)
	copy(buffer[at:], bytes)
	b.setField(alignment)

	return nil
}''', '''	if at := len(b.buffer); int(length)-position > cap(b.buffer)-at {
		head := int(padding) + b.layout.offsetType.Size()
		b.buffer = append(b.buffer, make([]byte, head)...)
		b.buffer = append(b.buffer, bytes...)
		b.startCounted(b.buffer, at, position, padding, count)
		b.setField(alignment)
		return nil
	}

	buffer, at := b.reserve(int(length) - position)
	at = b.startCounted(buffer, at, position, padding, count)
	copy(buffer[at:], bytes)
	b.setField(alignment)

	return nil
}''')
elif variant == 'javagrowth':
    # Java's #383: new bytes start with room for 128 bytes, and when a field
    # doesn't fit, the buffer makes room for the fields left in the table being
    # written, each as long and padded, up to twice what it needs or 64 KiB,
    # and grows by at least half
    patch('builder_buffer.go', 'firstCapacity = 256', 'firstCapacity = 128')
    patch('table_builder.go', 'return max(firstCapacity, int(uint64(header)+room))',
          'return max(firstCapacity, int(header)+0*int(room))')
    patch('table_builder.go', '\tcapacity := max(grownCapacity(cap(b.buffer)), length+count)\n',
          '\tneeded := length + count\n'
          '\tleft := max(0, int(b.fields)-int(b.set)-1)\n'
          '\troom := min(left*(count+7), max(2*needed, 64<<10))\n'
          '\tcapacity := max(needed+room, cap(b.buffer)+cap(b.buffer)/2)\n')
elif variant == 'javagrowth2':
    # Java's growth, but twofold rather than by half above 64 KiB, as this
    # branch's grows, so that a vector in place of many items doesn't
    # reallocate more often
    patch('builder_buffer.go', 'firstCapacity = 256', 'firstCapacity = 128')
    patch('table_builder.go', 'return max(firstCapacity, int(uint64(header)+room))',
          'return max(firstCapacity, int(header)+0*int(room))')
    patch('table_builder.go', '\tcapacity := max(grownCapacity(cap(b.buffer)), length+count)\n',
          '\tneeded := length + count\n'
          '\tleft := max(0, int(b.fields)-int(b.set)-1)\n'
          '\troom := min(left*(count+7), max(2*needed, 64<<10))\n'
          '\tgrown := cap(b.buffer) + cap(b.buffer)/2\n'
          '\tif cap(b.buffer) >= 64<<10 {\n'
          '\t\tgrown = 2 * cap(b.buffer)\n'
          '\t}\n'
          '\tcapacity := max(needed+room, grown)\n')
elif variant == 'keephalf':
    # A parent keeps a nested builder's table only when its buffer has no
    # more room past it than the table's length, so that what the builder
    # holds until the parent's table is written is at most twice the table
    patch('table_builder.go', 'return ok && builder.owner != callers && length >= keepFrom',
          'return ok && builder.owner != callers && length >= keepFrom &&\n'
          '\t\tcap(builder.buffer)-len(builder.buffer) <= length')
elif variant.startswith('keep'):
    # A parent keeps nested builders' tables from another length
    patch('builder_buffer.go', 'keepFrom = 128', f'keepFrom = {int(variant[4:])}')
else:
    sys.exit(f'unknown variant {variant}')
