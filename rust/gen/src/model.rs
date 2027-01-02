//! A checked schema, which the generators read: every type resolved, every
//! name unique and every layout within what tafla can write. An enum is its
//! underlying integer in the format, so a field of an enum is a scalar, or
//! an array of scalars, that names its enum beside its type. Tables and
//! structs nest in place at most 64 deep, so the generators and the methods
//! here can follow them by recursion.

#[derive(Debug)]
pub struct Schema {
    /// In declaration order, which the generators keep, except that C++ and
    /// TypeScript declare definitions after those that they read
    pub definitions: Vec<Definition>,
    /// In declaration order, apart from the definitions, none of which they
    /// depend on, so the generators declare them first
    pub enums: Vec<Enum>,
    /// How each table or struct is nested, by its index
    nesting: Vec<Nesting>,
    /// The alignment of each message and table, by its index, and 1 for each
    /// struct, whose layout has its alignment
    table_alignments: Vec<u8>,
}

#[derive(Debug)]
pub struct Definition {
    /// `PascalCase`
    pub name: String,
    pub docs: Vec<String>,
    pub kind: Kind,
    pub fields: Vec<Field>,
}

/// Names for some of the values of an integer type. A field of the enum
/// holds any value of that type, named or not, in the type's bytes.
#[derive(Debug)]
pub struct Enum {
    /// `PascalCase`
    pub name: String,
    pub docs: Vec<String>,
    /// The integer type that stores a value: any scalar but `bool` and the
    /// floats
    pub underlying: Scalar,
    /// At least one, each with a name and an integer of its own
    pub values: Vec<EnumValue>,
}

#[derive(Debug)]
pub struct EnumValue {
    /// `snake_case`
    pub name: String,
    pub docs: Vec<String>,
    /// Within the range of the enum's underlying type, the widest of which
    /// reach from an `int64`'s least to a `uint64`'s greatest
    pub value: i128,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A table that's sent on its own: it's read from bytes, with its layout
    Message(Layout),
    /// A table nested in a message or another table. It has no header and
    /// declares its own offset type, whichever parent holds it.
    Table(OffsetType),
    /// Scalars at fixed offsets, without a header or padding, read and
    /// written on their own, as a field of a table or in an array
    Struct(StructLayout),
}

/// The bytes that a struct takes, which the checker measures once
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StructLayout {
    /// The byte length of the struct: the sizes of its scalars in all
    pub size: usize,
    /// The alignment of an array of the struct: its largest scalar's size
    pub alignment: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub sized: bool,
    pub version: Option<u32>,
    /// The first version that the message's reader reads, if given by `since`
    pub since: Option<u32>,
    pub offset_type: OffsetType,
}

impl Layout {
    /// A table has offsets of its own type, without header slots.
    pub const fn nested(offset_type: OffsetType) -> Self {
        Self {
            sized: false,
            version: None,
            since: None,
            offset_type,
        }
    }

    /// Whether a reader can use the default layout, with no header and
    /// 32-bit offsets
    pub fn is_default(&self) -> bool {
        self.header_slots() == 0 && self.offset_type == OffsetType::Uint32
    }

    /// The versions that the message's reader reads, from the first to its
    /// own, when it has a version
    pub fn versions(&self) -> Option<(u32, u32)> {
        self.version
            .map(|version| (self.since.unwrap_or(version), version))
    }

    /// The byte position of a versioned message's version, after its length
    /// when it has one
    pub const fn version_position(&self) -> usize {
        if self.sized {
            self.offset_type.size()
        } else {
            0
        }
    }

    /// The comparisons left after reading the unsigned version slot. Even
    /// when every value fits the interval, readers still need the slot to
    /// fit in the bytes and may need its value for fields added later.
    pub fn version_check(&self) -> Option<VersionCheck> {
        let (first, last) = self.versions()?;
        if first == last {
            return Some(VersionCheck::Exact);
        }
        match (first > 0, u64::from(last) < self.offset_type.max_value()) {
            (true, true) => Some(VersionCheck::Between),
            (true, false) => Some(VersionCheck::AtLeast),
            (false, true) => Some(VersionCheck::AtMost),
            (false, false) => None,
        }
    }

    /// Whether a version is required but any value in its slot is supported
    pub fn reads_all_versions(&self) -> bool {
        self.version.is_some() && self.version_check().is_none()
    }

    /// The number of slots in the message's header, each of its offset
    /// size: its length's, when it's sized, and its version's, when it has
    /// one
    pub fn header_slots(&self) -> usize {
        usize::from(self.sized) + usize::from(self.version.is_some())
    }

    /// The byte length of the message's header, which its fields' offsets
    /// follow
    pub fn header_size(&self) -> usize {
        self.header_slots() * self.offset_type.size()
    }
}

/// Which versions a message accepts. An explicit `since` can equal the
/// message's version, so even an exact check can report a range error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VersionCheck {
    Exact,
    AtLeast,
    AtMost,
    Between,
}

/// The offset type of a message or table, which its `offset_type` attribute names
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OffsetType {
    Uint8,
    Uint16,
    Uint32,
}

impl OffsetType {
    /// The offset type of a schema's `offset_type` attribute, or `None` for
    /// any other name
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "uint8" => Some(Self::Uint8),
            "uint16" => Some(Self::Uint16),
            "uint32" => Some(Self::Uint32),
            _ => None,
        }
    }

    /// The type's name, as schemas spell it: `uint8`, `uint16` or `uint32`
    pub const fn name(self) -> &'static str {
        match self {
            Self::Uint8 => "uint8",
            Self::Uint16 => "uint16",
            Self::Uint32 => "uint32",
        }
    }

    /// The width of the type's header slots, offsets and counts
    pub const fn size(self) -> usize {
        match self {
            Self::Uint8 => 1,
            Self::Uint16 => 2,
            Self::Uint32 => 4,
        }
    }

    pub const fn max_value(self) -> u64 {
        match self {
            Self::Uint8 => 0xff,
            Self::Uint16 => 0xffff,
            Self::Uint32 => 0xffff_ffff,
        }
    }
}

#[derive(Debug)]
#[allow(clippy::struct_field_names)]
pub struct Field {
    /// `snake_case`
    pub name: String,
    pub docs: Vec<String>,
    pub field_type: FieldType,
    /// Whether a writer may leave the field out, with an offset of 0, which
    /// its reader checks for
    pub optional: bool,
    /// Whether the writer aligns the items of this vector of tables
    pub aligned: bool,
    /// The version of its message, or the revision of its table, that added
    /// the field: a reader finds it missing from a table written before
    pub since: Option<u32>,
    /// The value that the getter of a scalar that may be missing returns
    /// when the table lacks it, which the schema gives after `=`, or zero,
    /// or false, and `None` for every other field
    pub default: Option<ScalarValue>,
    /// The enum that names the values of a scalar or of an array's elements,
    /// by its index in [`Schema::enums`]. The field's type is the enum's
    /// underlying integer, so code that doesn't name the enum reads and
    /// writes the field as it is.
    pub enumeration: Option<usize>,
}

/// A scalar's value, as a default: an integer of any scalar integer type, a
/// float, which a `float32`'s default holds as the `float32` nearest to it,
/// or a bool
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScalarValue {
    Integer(i128),
    Float(f64),
    Bool(bool),
}

impl Field {
    /// Whether the field's getter returns the target's missing value for a
    /// table that doesn't hold it: an optional field left out, or a field
    /// that a later version or revision added
    pub const fn may_be_missing(&self) -> bool {
        self.optional || self.since.is_some()
    }
}

/// How a reader finds whether a table holds a field, as `SPEC.md` describes:
/// the checks that it makes before it reads the field, each of which finds
/// it missing. A required field has none: every table holds it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Presence {
    /// How the reader tells a table from before the version or revision
    /// that added the field, when a later one did
    pub added: Option<Added>,
    /// Whether the reader compares the field's offset with an absent
    /// field's, which is 0 from the table's start: for an optional field,
    /// and for a field that a later revision added, whose offset may lie in
    /// the padding before an aligned first value, which reads as 0
    pub checks_offset: bool,
}

/// How a reader tells a table from before the version or revision that
/// added a field, which doesn't hold it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Added {
    /// A message with a version holds the field from this version, which
    /// its reader reads from the header, and without reading the field's
    /// offset
    Version(u32),
    /// Any other table holds the field's offset when its offsets end, at
    /// `end` bytes from the table's start, no later than its first value
    /// starts, which its first field's offset gives, counted from the
    /// table's start too. A table of an earlier revision has fewer offsets,
    /// and its first value starts sooner.
    Revision { end: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldType {
    Scalar(Scalar),
    /// An array of a scalar. An array of bools is a `uint8` array of 0 and
    /// 1, whose bytes read as true where they aren't 0.
    Array(Scalar),
    String,
    /// A vector of strings: a count, the end of each string, and the
    /// strings' UTF-8, one after another
    StringVector,
    /// A struct, in place, by its index in [`Schema::definitions`]
    Struct(usize),
    /// An array of structs, by the structs' index in [`Schema::definitions`]
    StructArray(usize),
    /// A nested table, by its index in [`Schema::definitions`]
    Table(usize),
    /// A vector of tables, by the tables' index in [`Schema::definitions`]
    Vector(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    /// One byte, which writers write as 0 or 1 and readers read as true when
    /// it isn't 0
    Bool,
    Int8,
    Uint8,
    Int16,
    Uint16,
    Int32,
    Uint32,
    Int64,
    Uint64,
    /// An IEEE 754 binary16, which writers round to from wider floats
    Float16,
    Float32,
    Float64,
}

impl Scalar {
    pub const ALL: [Self; 12] = [
        Self::Bool,
        Self::Int8,
        Self::Uint8,
        Self::Int16,
        Self::Uint16,
        Self::Int32,
        Self::Uint32,
        Self::Int64,
        Self::Uint64,
        Self::Float16,
        Self::Float32,
        Self::Float64,
    ];

    /// The name in schemas, which every runtime's getters and setters use
    /// too, but for `bool`'s, which are those of its [`stored()`](Self::stored)
    /// scalar
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bool => "bool",
            Self::Int8 => "int8",
            Self::Uint8 => "uint8",
            Self::Int16 => "int16",
            Self::Uint16 => "uint16",
            Self::Int32 => "int32",
            Self::Uint32 => "uint32",
            Self::Int64 => "int64",
            Self::Uint64 => "uint64",
            Self::Float16 => "float16",
            Self::Float32 => "float32",
            Self::Float64 => "float64",
        }
    }

    pub const fn size(self) -> u8 {
        match self {
            Self::Bool | Self::Int8 | Self::Uint8 => 1,
            Self::Int16 | Self::Uint16 | Self::Float16 => 2,
            Self::Int32 | Self::Uint32 | Self::Float32 => 4,
            Self::Int64 | Self::Uint64 | Self::Float64 => 8,
        }
    }

    /// The scalar that the runtimes read and write this one as, since they
    /// have no getters and setters of bools: `uint8` for a `bool`, and the
    /// scalar itself for every other
    pub const fn stored(self) -> Self {
        match self {
            Self::Bool => Self::Uint8,
            scalar => scalar,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|scalar| scalar.name() == name)
    }

    /// The least and the greatest value of an integer type, and `None` for
    /// `bool` and the floats
    pub const fn integer_range(self) -> Option<(i128, i128)> {
        // The widening casts are lossless, and `From` isn't const
        #[allow(clippy::cast_lossless)]
        match self {
            Self::Int8 => Some((i8::MIN as i128, i8::MAX as i128)),
            Self::Uint8 => Some((0, u8::MAX as i128)),
            Self::Int16 => Some((i16::MIN as i128, i16::MAX as i128)),
            Self::Uint16 => Some((0, u16::MAX as i128)),
            Self::Int32 => Some((i32::MIN as i128, i32::MAX as i128)),
            Self::Uint32 => Some((0, u32::MAX as i128)),
            Self::Int64 => Some((i64::MIN as i128, i64::MAX as i128)),
            Self::Uint64 => Some((0, u64::MAX as i128)),
            Self::Bool | Self::Float16 | Self::Float32 | Self::Float64 => None,
        }
    }
}

/// A table can be an item of vectors with the same offset type, a
/// different one, or both. Only in the last case does the generated view
/// need to choose the bounds at run time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemBounds {
    InPlace,
    Bounded,
    ByOffsetType,
}

#[derive(Clone, Default, Debug)]
struct Nesting {
    /// A struct held by an array needs a view of its items.
    in_array: bool,
    /// Counts both table fields and vectors.
    different_offsets: bool,
    /// The slot sizes of every vector holding this table. The three
    /// widths, 1, 2 and 4, are distinct bits.
    vector_widths: usize,
}

/// The one width in a set of slot sizes, if there is just one.
fn single_offset_type(widths: usize) -> Option<OffsetType> {
    match widths {
        1 => Some(OffsetType::Uint8),
        2 => Some(OffsetType::Uint16),
        4 => Some(OffsetType::Uint32),
        _ => None,
    }
}

impl Schema {
    /// The schema of checked definitions, whose fields' indices are their
    /// positions in `definitions`. It finds what the generators ask of each
    /// definition once, so that generating code takes time in proportion to
    /// the schema.
    pub fn new(definitions: Vec<Definition>, enums: Vec<Enum>) -> Self {
        let mut nesting = vec![Nesting::default(); definitions.len()];

        for parent in &definitions {
            for field in &parent.fields {
                match field.field_type {
                    FieldType::StructArray(index) => nesting[index].in_array = true,
                    FieldType::Table(index) | FieldType::Vector(index) => {
                        let different = parent.offset_type() != definitions[index].offset_type();
                        let usage = &mut nesting[index];
                        usage.different_offsets |= different;

                        if matches!(field.field_type, FieldType::Vector(_)) {
                            usage.vector_widths |= parent.offset_type().size();
                        }
                    }
                    _ => {}
                }
            }
        }

        let table_alignments = table_alignments(&definitions);
        Self {
            definitions,
            enums,
            nesting,
            table_alignments,
        }
    }

    /// Whether a table has a parent whose offset type differs from its own
    pub fn changes_offsets(&self, index: usize) -> bool {
        self.nesting[index].different_offsets
    }

    /// The offset type for the count and ends, if every vector of this
    /// table has the same one
    pub(crate) fn vector_offset_type(&self, index: usize) -> Option<OffsetType> {
        single_offset_type(self.nesting[index].vector_widths)
    }

    /// The slot width left after the reader has handled vectors of the
    /// item's own offset type in place. Two other widths need a general
    /// reader even though both bound each item by its end.
    pub(crate) fn bounded_vector_offset_type(&self, index: usize) -> Option<OffsetType> {
        let item = self.definition(index).offset_type().size();
        single_offset_type(self.nesting[index].vector_widths & !item)
    }

    /// How far a reader of a vector's item may read
    ///
    /// # Panics
    ///
    /// If the table isn't an item of a vector.
    pub fn item_bounds(&self, index: usize) -> ItemBounds {
        let widths = self.nesting[index].vector_widths;
        assert_ne!(widths, 0, "an item of a vector");
        let item = self.definition(index).offset_type().size();
        if widths == item {
            ItemBounds::InPlace
        } else if widths & item == 0 {
            ItemBounds::Bounded
        } else {
            ItemBounds::ByOffsetType
        }
    }

    pub fn definition(&self, index: usize) -> &Definition {
        &self.definitions[index]
    }

    pub fn enumeration(&self, index: usize) -> &Enum {
        &self.enums[index]
    }

    /// Whether a vector or an array of structs holds the definition at
    /// `index`, so that the generators write a view of its items
    pub fn is_item(&self, index: usize) -> bool {
        let nested = &self.nesting[index];
        nested.in_array || nested.vector_widths != 0
    }

    /// The definitions selected by `matches` and every definition that
    /// contains one, directly or through nested tables or vectors. Traverse
    /// each edge once, even for recursive vectors.
    pub(crate) fn containing(&self, matches: impl Fn(usize, &Definition) -> bool) -> Vec<bool> {
        let mut found = vec![false; self.definitions.len()];
        let mut pending = Vec::new();
        for (index, definition) in self.definitions.iter().enumerate() {
            if matches(index, definition) {
                pending.push(index);
            }
        }
        if pending.is_empty() {
            return found;
        }

        let mut parents = vec![Vec::new(); self.definitions.len()];
        for (index, definition) in self.definitions.iter().enumerate() {
            for table in definition.held_tables() {
                parents[table].push(index);
            }
        }
        while let Some(index) = pending.pop() {
            if !found[index] {
                found[index] = true;
                pending.extend(&parents[index]);
            }
        }
        found
    }

    /// The scalars of a struct in order, those of the structs in it in their
    /// place
    pub fn struct_scalars(&self, definition: &Definition) -> Vec<Scalar> {
        let mut scalars = Vec::new();
        self.push_scalars(definition, &mut scalars);
        scalars
    }

    fn push_scalars(&self, definition: &Definition, scalars: &mut Vec<Scalar>) {
        for field in &definition.fields {
            match field.field_type {
                FieldType::Scalar(scalar) => scalars.push(scalar),
                FieldType::Struct(index) => self.push_scalars(self.definition(index), scalars),
                _ => unreachable!("structs hold scalars and structs only"),
            }
        }
    }

    /// The enum of each of a struct's scalars, by its index in
    /// [`Schema::enums`], in the order of
    /// [`struct_scalars()`](Self::struct_scalars)
    pub fn struct_enums(&self, definition: &Definition) -> Vec<Option<usize>> {
        let mut enums = Vec::new();
        self.push_enums(definition, &mut enums);
        enums
    }

    fn push_enums(&self, definition: &Definition, enums: &mut Vec<Option<usize>>) {
        for field in &definition.fields {
            match field.field_type {
                FieldType::Scalar(_) => enums.push(field.enumeration),
                FieldType::Struct(index) => self.push_enums(self.definition(index), enums),
                _ => unreachable!("structs hold scalars and structs only"),
            }
        }
    }

    /// The largest alignment of the table's arrays and its aligned
    /// children, even optional ones, or 1 if it has none
    pub fn table_alignment(&self, index: usize) -> u8 {
        self.table_alignments[index]
    }

    /// The alignment of a nested table, or `None` if it can start at any byte
    pub(crate) fn padding_alignment(&self, index: usize) -> Option<u8> {
        let alignment = self.table_alignment(index);
        (alignment > 1).then_some(alignment)
    }

    pub(crate) fn table_may_need_padding(&self, index: usize) -> bool {
        self.padding_alignment(index).is_some()
    }

    /// The alignment of an `aligned` vector's items. The checker requires
    /// it to be greater than 1.
    pub fn item_alignment(&self, field: &Field) -> Option<u8> {
        if let FieldType::Vector(index) = field.field_type
            && field.aligned
        {
            Some(self.table_alignment(index))
        } else {
            None
        }
    }
}

/// A table inherits the alignment of tables nested in it and of items of
/// aligned vectors. Vectors can be recursive. Propagate each increase back
/// to the parents, at most three times per edge (2, 4 and 8).
fn table_alignments(definitions: &[Definition]) -> Vec<u8> {
    let mut parents = vec![Vec::new(); definitions.len()];
    let mut alignments = vec![1; definitions.len()];
    let mut pending = Vec::new();

    for (index, definition) in definitions.iter().enumerate() {
        let mut largest = 1;
        for field in &definition.fields {
            match field.field_type {
                FieldType::Array(scalar) => largest = largest.max(scalar.size()),
                FieldType::StructArray(item) => {
                    largest = largest.max(definitions[item].struct_layout().alignment);
                }
                FieldType::Table(child) => parents[child].push(index),
                FieldType::Vector(child) if field.aligned => parents[child].push(index),
                _ => {}
            }
        }
        if largest > 1 {
            alignments[index] = largest;
            pending.push(index);
        }
    }

    while let Some(child) = pending.pop() {
        for &parent in &parents[child] {
            if alignments[parent] < alignments[child] {
                alignments[parent] = alignments[child];
                pending.push(parent);
            }
        }
    }
    alignments
}

impl Definition {
    /// The definitions of the tables that the definition holds, nested in a
    /// field or as a vector's items, one for each such field in the order
    /// declared, so that a table held twice, or holding itself, comes as
    /// often as it's held. Only the generators that search them call it, and
    /// it stays out of the crate's API, which `Schema::definitions` reaches.
    pub(crate) fn held_tables(&self) -> impl Iterator<Item = usize> + '_ {
        self.fields
            .iter()
            .filter_map(|field| match field.field_type {
                FieldType::Table(index) | FieldType::Vector(index) => Some(index),
                _ => None,
            })
    }

    /// Whether any field may be missing from a table, so that the table's
    /// length and what its reader reads depend on which fields it holds
    pub fn has_missing_fields(&self) -> bool {
        self.fields.iter().any(Field::may_be_missing)
    }

    /// How a reader finds whether a table holds field `index`, which every
    /// target's generated code checks in its own syntax
    pub fn presence(&self, index: usize) -> Presence {
        let field = &self.fields[index];
        let added = field.since.map(|since| self.added(index, since));
        let by_revision = matches!(added, Some(Added::Revision { .. }));

        Presence {
            added,
            checks_offset: field.optional || by_revision,
        }
    }

    /// Whether a message's reader holds the version that it read after its
    /// constructor checks it: exactly when the getter of a field that a
    /// later version added compares it, as [`Definition::presence()`] finds.
    /// A message that reads several versions, but whose fields every one of
    /// them holds, needs only the check.
    pub fn holds_version(&self) -> bool {
        (0..self.fields.len())
            .any(|index| matches!(self.presence(index).added, Some(Added::Version(_))))
    }

    /// How a reader tells a table from before version or revision `since`,
    /// which added field `index`: by a message's version, when it has one,
    /// and otherwise by where the field's offset ends, after a message's
    /// header or from a nested table's start
    fn added(&self, index: usize, since: u32) -> Added {
        match self.kind {
            Kind::Message(layout) if layout.version.is_some() => Added::Version(since),
            Kind::Message(layout) => Added::Revision {
                end: layout.header_size() + (index + 1) * layout.offset_type.size(),
            },
            Kind::Table(offset_type) => Added::Revision {
                end: (index + 1) * offset_type.size(),
            },
            Kind::Struct(_) => unreachable!("the checker gives a struct's fields no `since`"),
        }
    }

    pub const fn layout(&self) -> Option<Layout> {
        match self.kind {
            Kind::Message(layout) => Some(layout),
            Kind::Table(_) | Kind::Struct(_) => None,
        }
    }

    /// The offset type of a message or table
    ///
    /// # Panics
    ///
    /// If this is a struct.
    pub const fn offset_type(&self) -> OffsetType {
        match self.kind {
            Kind::Message(layout) => layout.offset_type,
            Kind::Table(offset_type) => offset_type,
            Kind::Struct(_) => panic!("a struct has no offsets"),
        }
    }

    pub const fn is_table(&self) -> bool {
        matches!(self.kind, Kind::Table(_))
    }

    pub const fn is_struct(&self) -> bool {
        matches!(self.kind, Kind::Struct(_))
    }

    /// The size and alignment of a struct
    ///
    /// # Panics
    ///
    /// If it isn't a struct.
    pub fn struct_layout(&self) -> StructLayout {
        match self.kind {
            Kind::Struct(layout) => layout,
            Kind::Message(_) | Kind::Table(_) => unreachable!("only structs have a struct layout"),
        }
    }
}

/// The strongly connected component of each definition, by its index, in
/// the graph whose edges lead from each definition to the definitions that
/// `edges` gives: two definitions lie in the same component exactly when each
/// reaches the other. Tarjan's algorithm finds them in a single search, which
/// runs from a stack rather than by recursion, so that long chains of
/// definitions don't overflow it.
pub fn strongly_connected_components<'a, I>(
    definitions: &'a [Definition],
    edges: impl Fn(&'a Definition) -> I,
) -> Vec<usize>
where
    I: Iterator<Item = usize>,
{
    let count = definitions.len();
    let mut components = vec![0; count];
    let mut next_component = 0;

    // Each definition's position in the order that the search reaches them,
    // and the earliest position reachable from it through definitions whose
    // component isn't complete
    let mut reached: Vec<Option<usize>> = vec![None; count];
    let mut lowest = vec![0; count];
    let mut next_position = 0;
    // The definitions reached whose component isn't complete, in the order
    // reached, so that each component lies at the top once complete
    let mut incomplete = Vec::new();
    let mut is_incomplete = vec![false; count];
    // The definitions from the root to the one being searched, each with the
    // definitions it leads to that are left to search
    let mut path = Vec::new();

    for root in 0..count {
        let mut entering = reached[root].is_none().then_some(root);

        loop {
            if let Some(index) = entering.take() {
                reached[index] = Some(next_position);
                lowest[index] = next_position;
                next_position += 1;
                incomplete.push(index);
                is_incomplete[index] = true;
                path.push((index, edges(&definitions[index])));
            }

            let Some((index, next)) = path.last_mut() else {
                break;
            };
            let index = *index;

            if let Some(inner) = next.next() {
                if let Some(position) = reached[inner] {
                    if is_incomplete[inner] {
                        lowest[index] = lowest[index].min(position);
                    }
                } else {
                    entering = Some(inner);
                }
                continue;
            }

            path.pop();
            if let Some(&(parent, _)) = path.last() {
                lowest[parent] = lowest[parent].min(lowest[index]);
            }

            // The definition is its component's first, and the component
            // is complete
            if Some(lowest[index]) == reached[index] {
                let start = incomplete
                    .iter()
                    .rposition(|&member| member == index)
                    .expect("a definition is incomplete until its component is");
                for member in incomplete.drain(start..) {
                    is_incomplete[member] = false;
                    components[member] = next_component;
                }
                next_component += 1;
            }
        }
    }

    components
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A field of type `int32`, optional or added `since` a version or
    /// revision
    fn field(optional: bool, since: Option<u32>) -> Field {
        Field {
            name: "field".to_owned(),
            docs: Vec::new(),
            field_type: FieldType::Scalar(Scalar::Int32),
            optional,
            aligned: false,
            since,
            default: None,
            enumeration: None,
        }
    }

    /// A definition of `kind` with a required first field and `field` after
    /// two more, at index 3
    fn with_fourth(kind: Kind, fourth: Field) -> Definition {
        Definition {
            name: "Table".to_owned(),
            docs: Vec::new(),
            kind,
            fields: vec![
                field(false, None),
                field(false, None),
                field(false, None),
                fourth,
            ],
        }
    }

    const fn message(sized: bool, version: Option<u32>, offset_type: OffsetType) -> Kind {
        Kind::Message(Layout {
            sized,
            version,
            since: None,
            offset_type,
        })
    }

    #[test]
    fn a_version_check_omits_bounds_guaranteed_by_the_slot() {
        for offset_type in [OffsetType::Uint8, OffsetType::Uint16, OffsetType::Uint32] {
            let max = u32::try_from(offset_type.max_value()).unwrap();
            for (since, last, expected) in [
                (Some(0), max, None),
                (Some(0), max - 1, Some(VersionCheck::AtMost)),
                (Some(1), max, Some(VersionCheck::AtLeast)),
                (Some(1), max - 1, Some(VersionCheck::Between)),
                (Some(0), 0, Some(VersionCheck::Exact)),
                (Some(1), 1, Some(VersionCheck::Exact)),
                (Some(max), max, Some(VersionCheck::Exact)),
                (None, max, Some(VersionCheck::Exact)),
            ] {
                let layout = Layout {
                    sized: false,
                    version: Some(last),
                    since,
                    offset_type,
                };
                assert_eq!(layout.version_check(), expected, "{layout:?}");
            }
        }
    }

    #[test]
    fn a_required_field_has_no_checks() {
        let definition = with_fourth(
            message(true, Some(3), OffsetType::Uint32),
            field(false, None),
        );
        assert_eq!(definition.presence(3), Presence::default());

        let definition = with_fourth(Kind::Table(OffsetType::Uint32), field(false, None));
        assert_eq!(definition.presence(0), Presence::default());
    }

    #[test]
    fn an_optional_field_compares_its_offset() {
        let expected = Presence {
            added: None,
            checks_offset: true,
        };
        for kind in [
            message(false, None, OffsetType::Uint8),
            message(true, Some(2), OffsetType::Uint16),
            Kind::Table(OffsetType::Uint32),
        ] {
            assert_eq!(
                with_fourth(kind, field(true, None)).presence(3),
                expected,
                "{kind:?}"
            );
        }
    }

    #[test]
    fn a_versioned_message_finds_a_later_field_by_its_version() {
        for sized in [false, true] {
            for offset_type in [OffsetType::Uint8, OffsetType::Uint16, OffsetType::Uint32] {
                let kind = message(sized, Some(5), offset_type);

                let added = with_fourth(kind, field(false, Some(4))).presence(3);
                assert_eq!(
                    added,
                    Presence {
                        added: Some(Added::Version(4)),
                        checks_offset: false,
                    },
                    "{kind:?}"
                );

                let optional = with_fourth(kind, field(true, Some(4))).presence(3);
                assert_eq!(
                    optional,
                    Presence {
                        added: Some(Added::Version(4)),
                        checks_offset: true,
                    },
                    "{kind:?}"
                );
            }
        }
    }

    /// The offsets of fields 0 to 3 end after the header, of the length
    /// when the message is sized, at 4 offsets of the offset size
    #[test]
    fn a_message_without_a_version_finds_a_later_field_by_its_offsets_end() {
        let cases = [
            (false, OffsetType::Uint8, 4),
            (true, OffsetType::Uint8, 5),
            (false, OffsetType::Uint16, 8),
            (true, OffsetType::Uint16, 10),
            (false, OffsetType::Uint32, 16),
            (true, OffsetType::Uint32, 20),
        ];

        for (sized, offset_type, end) in cases {
            for optional in [false, true] {
                let kind = message(sized, None, offset_type);
                let presence = with_fourth(kind, field(optional, Some(2))).presence(3);
                assert_eq!(
                    presence,
                    Presence {
                        added: Some(Added::Revision { end }),
                        checks_offset: true,
                    },
                    "{kind:?}, optional: {optional}"
                );
            }
        }
    }

    /// A nested table's offsets start at its first byte, each of its own
    /// offset type, whichever parent holds it.
    #[test]
    fn a_nested_table_finds_a_later_field_by_its_offsets_end() {
        for (offsets, end) in [
            (OffsetType::Uint8, 4),
            (OffsetType::Uint16, 8),
            (OffsetType::Uint32, 16),
        ] {
            for optional in [false, true] {
                let table = with_fourth(Kind::Table(offsets), field(optional, Some(2)));
                assert_eq!(
                    table.presence(3),
                    Presence {
                        added: Some(Added::Revision { end }),
                        checks_offset: true,
                    },
                    "{offsets:?}, optional: {optional}"
                );
            }
        }
    }

    #[test]
    fn bounded_items_can_have_one_or_several_vector_offset_types() {
        let schema = crate::parse(
            "table Shared (offset_type: uint8) { id: uint32; }
             table Single (offset_type: uint8) { id: uint32; }
             message Narrow (offset_type: uint16) { left: [Shared]; right: [Single]; }
             message Wide { items: [Shared]; first: Single; }
             message Another (offset_type: uint16) { left: [Shared]; right: [Single]; }",
        )
        .unwrap();

        // Both readers stop at each item's end. Only Single's vectors all
        // use the same type for their ends. The field in Wide has no ends.
        assert_eq!(schema.item_bounds(0), ItemBounds::Bounded);
        assert_eq!(schema.item_bounds(1), ItemBounds::Bounded);
        assert_eq!(schema.vector_offset_type(0), None);
        assert_eq!(schema.vector_offset_type(1), Some(OffsetType::Uint16));
    }

    #[test]
    fn vectors_read_in_place_do_not_determine_the_width_of_a_bounded_read() {
        let schema = crate::parse(
            "table Two { id: uint32; }
             table Three { id: uint32; }
             message Wide { left: [Two]; right: [Three]; }
             message Narrow (offset_type: uint16) { left: [Two]; right: [Three]; }
             message Tiny (offset_type: uint8) { right: [Three]; }",
        )
        .unwrap();

        for index in 0..2 {
            assert_eq!(schema.item_bounds(index), ItemBounds::ByOffsetType);
            assert_eq!(schema.vector_offset_type(index), None);
        }
        assert_eq!(
            schema.bounded_vector_offset_type(0),
            Some(OffsetType::Uint16)
        );
        assert_eq!(schema.bounded_vector_offset_type(1), None);
    }

    #[test]
    fn an_optional_array_aligns_every_table_in_a_cycle_of_aligned_vectors() {
        let schema = crate::parse(
            "message Root { first: Branch; }
             table Branch { children: [Node] (aligned); }
             table Node { leaf: Leaf; }
             table Leaf { branches: [Branch]? (aligned); values: [float64]?; }
             message Packed { nodes: [Node]; }",
        )
        .unwrap();

        for index in 0..4 {
            assert_eq!(
                schema.table_alignment(index),
                8,
                "{}",
                schema.definition(index).name
            );
        }
        assert_eq!(
            schema.item_alignment(&schema.definition(1).fields[0]),
            Some(8)
        );
        assert_eq!(
            schema.item_alignment(&schema.definition(3).fields[0]),
            Some(8)
        );
        assert_eq!(schema.table_alignment(4), 1);
        assert_eq!(schema.item_alignment(&schema.definition(4).fields[0]), None);
    }

    #[test]
    fn a_message_holds_its_version_for_the_fields_that_later_versions_added() {
        let ranged = message(true, Some(2), OffsetType::Uint16);
        assert!(with_fourth(ranged, field(false, Some(2))).holds_version());
        assert!(with_fourth(ranged, field(true, Some(2))).holds_version());

        // It reads versions 1 and 2, but every field is in both
        assert!(!with_fourth(ranged, field(false, None)).holds_version());
        assert!(!with_fourth(ranged, field(true, None)).holds_version());

        // A revision is found from the offsets, without a version
        let unversioned = message(true, None, OffsetType::Uint16);
        assert!(!with_fourth(unversioned, field(false, Some(2))).holds_version());
        assert!(
            !with_fourth(Kind::Table(OffsetType::Uint32), field(false, Some(2))).holds_version()
        );
    }

    #[test]
    fn layouts_measure_their_headers() {
        let cases = [
            (false, None, OffsetType::Uint8, 0, 0),
            (true, None, OffsetType::Uint8, 1, 1),
            (false, Some(1), OffsetType::Uint16, 1, 2),
            (true, Some(1), OffsetType::Uint16, 2, 4),
            (true, None, OffsetType::Uint32, 1, 4),
            (true, Some(1), OffsetType::Uint32, 2, 8),
        ];

        for (sized, version, offset_type, slots, size) in cases {
            let layout = Layout {
                sized,
                version,
                since: None,
                offset_type,
            };
            assert_eq!(layout.header_slots(), slots, "{layout:?}");
            assert_eq!(layout.header_size(), size, "{layout:?}");
        }
    }
}
