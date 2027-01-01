package io.github.snovader.tafla.test;

import io.github.snovader.tafla.OffsetType;
import io.github.snovader.tafla.test.FieldDescription.*;
import net.jqwik.api.*;
import org.jspecify.annotations.Nullable;

import java.lang.reflect.Constructor;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.ParameterizedType;
import java.lang.reflect.RecordComponent;
import java.nio.Buffer;
import java.nio.ByteBuffer;
import java.util.*;

import static io.github.snovader.tafla.test.GeneratedDescriptions.*;
import static org.junit.jupiter.api.Assertions.*;

/**
 * Reflection over the records that tafla-gen generates: the {@code Fields} of a message or of a
 * table nested in one, and a struct. Each component of a record is a field, whose Java type gives
 * its shape, such as a {@code List} of another {@code Fields}, a vector of tables, and whether a
 * {@code @Nullable} annotation leaves it out. Java's types don't name every scalar type: a
 * {@code short} is a uint8 or an int16, an {@code int} a uint16 or an int32, a {@code long} a
 * uint32, an int64 or a uint64, and a {@code float} a float16 or a float32, so
 * {@link GeneratedCode#KINDS} gives the scalar type of each such component.
 *
 * <p>From the fields it generates arbitrary records, describes their tables in the conformance
 * suite's model, as {@link GeneratedDescriptions} does, and reads a table back into the same model
 * through its getters, each scalar that {@code has<Field>()} doesn't find, and each value that a
 * getter returns {@code null} for, as an {@link AbsentField}.</p>
 */
final class GeneratedFields {
    /** How many levels of vectors of tables a message nests below itself at most */
    static final int VECTOR_DEPTH = 3;

    private static final ClassValue<List<Field>> FIELDS = new ClassValue<>() {
        @Override
        protected List<Field> computeValue(Class<?> type) {
            return Arrays.stream(type.getRecordComponents()).map(component -> fieldOf(type, component)).toList();
        }
    };

    private GeneratedFields() {}

    /** What a field holds, by the Java type of its component */
    enum Shape {
        /** An integer or float of {@link Field#type()} */
        SCALAR,
        BOOL,
        /** An array of {@link Field#type()} */
        ARRAY,
        BOOL_ARRAY,
        STRING,
        STRING_VECTOR,
        /** A struct, the {@link Field#record()} */
        STRUCT,
        /** An array of the struct {@link Field#record()} */
        STRUCT_ARRAY,
        /** A nested table of the {@code Fields} {@link Field#record()} */
        TABLE,
        /** A vector of tables of the {@code Fields} {@link Field#record()} */
        VECTOR
    }

    /**
     * A field of a generated record
     *
     * @param name the name of its component, and of its getter
     * @param type the type of a scalar or of an array's elements
     * @param record the struct or the {@code Fields} of a table, which the field holds, alone or in
     *     an array or a vector
     * @param nullable whether its component is {@code @Nullable}, for a field that writers may leave
     *     out
     */
    record Field(
        String name,
        Shape shape,
        @Nullable ScalarType type,
        @Nullable Class<?> record,
        boolean nullable,
        Method accessor
    ) {
        ScalarType scalarType() {
            return Objects.requireNonNull(type, name);
        }

        Class<?> recordType() {
            return Objects.requireNonNull(record, name);
        }

        /** {@return the table that the field holds or nests in a vector, of the offset type that its schema gives it} */
        private TableDescription nested(List<FieldDescription> fields) {
            var offsetType = GeneratedCode.OFFSET_TYPES.getOrDefault(nameOf(recordType()), OffsetType.UINT32);
            return new TableDescription(LayoutDescription.headerless(offsetType), OptionalLong.empty(), fields);
        }

        /** A table nested from its builder at its default alignment, as generated code nests it */
        TableField table(List<FieldDescription> fields) {
            return new TableField(Source.BUILDER, nested(fields), OptionalInt.empty());
        }

        /** A table in a vector, from its builder, as generated code writes it */
        NestedTable item(List<FieldDescription> fields) {
            return new NestedTable(Source.BUILDER, nested(fields));
        }

        /** {@return a vector of the items, padded to the alignment that its schema gives it, if any} */
        VectorField vector(List<NestedTable> items) {
            var alignment = GeneratedCode.ALIGNMENTS.get(nameOf(accessor.getDeclaringClass()) + "." + name);
            return new VectorField(items, alignment == null ? OptionalInt.empty() : OptionalInt.of(alignment));
        }
    }

    /** {@return the fields of a generated record, those of a struct its scalars and structs} */
    static List<Field> fieldsOf(Class<?> recordType) {
        return FIELDS.get(recordType);
    }

    /**
     * {@return the name of a generated type, after its schema}, such as {@code shapes.Point} and
     * {@code shapes.Point.Fields}
     */
    static String nameOf(Class<?> type) {
        var schemaPackage = type.getPackageName();
        var schema = schemaPackage.substring(schemaPackage.lastIndexOf('.') + 1);

        return schema + "." + type.getName().substring(schemaPackage.length() + 1).replace('$', '.');
    }

    private static Field fieldOf(Class<?> owner, RecordComponent component) {
        var name = component.getName();
        var type = component.getType();
        var nullable = component.getAnnotatedType().isAnnotationPresent(Nullable.class);
        var accessor = component.getAccessor();

        if (type == boolean.class || type == Boolean.class) {
            return new Field(name, Shape.BOOL, null, null, nullable, accessor);
        }
        if (type == boolean[].class) {
            return new Field(name, Shape.BOOL_ARRAY, null, null, nullable, accessor);
        }
        if (type == String.class) {
            return new Field(name, Shape.STRING, null, null, nullable, accessor);
        }
        if (type.isPrimitive() || Number.class.isAssignableFrom(type)) {
            return new Field(name, Shape.SCALAR, kindOf(owner, name, unboxed(type)), null, nullable, accessor);
        }
        if (type.isArray() && type.componentType().isPrimitive()) {
            return new Field(name, Shape.ARRAY, kindOf(owner, name, type.componentType()), null, nullable, accessor);
        }
        if (type.isArray()) {
            return new Field(name, Shape.STRUCT_ARRAY, null, type.componentType(), nullable, accessor);
        }
        if (type == List.class) {
            var item = (Class<?>) ((ParameterizedType) component.getGenericType()).getActualTypeArguments()[0];
            return item == String.class
                ? new Field(name, Shape.STRING_VECTOR, null, null, nullable, accessor)
                : new Field(name, Shape.VECTOR, null, item, nullable, accessor);
        }
        if (isStruct(type)) {
            return new Field(name, Shape.STRUCT, null, type, nullable, accessor);
        }
        if (type.isRecord()) {
            return new Field(name, Shape.TABLE, null, type, nullable, accessor);
        }

        throw new IllegalStateException(nameOf(owner) + "." + name + " is of a type that no field has: " + type);
    }

    /** {@return whether a generated type is a struct: a record of its size} */
    static boolean isStruct(Class<?> type) {
        try {
            return type.isRecord() && type.getField("SIZE").getType() == int.class;
        } catch (NoSuchFieldException ignored) {
            return false;
        }
    }

    /**
     * {@return the scalar type of a component of a Java type}: an int8 or a float64, which only
     * one type is, or the type that {@link GeneratedCode#KINDS} gives it, which a Java value of
     * {@code javaType} holds
     */
    private static ScalarType kindOf(Class<?> owner, String name, Class<?> javaType) {
        if (javaType == byte.class) {
            return ScalarType.INT8;
        }
        if (javaType == double.class) {
            return ScalarType.FLOAT64;
        }

        var field = nameOf(owner) + "." + name;
        var kind = GeneratedCode.KINDS.getOrDefault(nameOf(owner), Map.of()).get(name);
        if (kind == null) {
            throw new IllegalStateException("GeneratedCode.KINDS gives no scalar type of " + field + ", a " + javaType);
        }
        if (kind.javaType() != javaType) {
            throw new IllegalStateException(String.format("%s is a %s, which isn't a %s", field, javaType, kind));
        }

        return kind;
    }

    /** {@return the primitive type of a box, such as the {@code Long} of a field that may be left out} */
    private static Class<?> unboxed(Class<?> type) {
        return java.lang.invoke.MethodType.methodType(type).unwrap().returnType();
    }

    // Arbitrary records

    /**
     * {@return arbitrary records of the type}, with values over each type's whole range, as
     * {@link FieldValues} gives them, each field that may be left out {@code null} half the time,
     * and vectors of tables {@code depth} levels deep at most, and empty below them
     */
    static Arbitrary<Object> valuesOf(Class<?> recordType, int depth) {
        var values = fieldsOf(recordType).stream().map(field -> valuesOf(field, depth)).toList();
        return Combinators.combine(values).as(components -> construct(recordType, components));
    }

    private static Arbitrary<@Nullable Object> valuesOf(Field field, int depth) {
        var values = switch (field.shape()) {
            case SCALAR -> scalars(field.scalarType());
            case BOOL -> Arbitraries.of(false, true).map(Object.class::cast);
            case ARRAY -> arrays(field.scalarType());
            case BOOL_ARRAY -> FieldValues.boolArrays().map(Object.class::cast);
            case STRING -> FieldValues.strings().map(Object.class::cast);
            case STRING_VECTOR -> Descriptions.vectorStrings()
                .list()
                .ofMaxSize(Descriptions.MAX_STRINGS)
                .map(Object.class::cast);
            case STRUCT -> valuesOf(field.recordType(), depth);
            case STRUCT_ARRAY -> valuesOf(field.recordType(), depth)
                .list()
                .ofMaxSize(Descriptions.MAX_STRUCTS)
                .map(structs -> arrayOf(field.recordType(), structs));
            case TABLE -> valuesOf(field.recordType(), depth);
            case VECTOR -> depth == 0
                ? Arbitraries.just((Object) List.of())
                : valuesOf(field.recordType(), depth - 1)
                    .list()
                    .ofMaxSize(Descriptions.MAX_ITEMS)
                    .map(Object.class::cast);
        };

        return field.nullable() ? values.injectNull(0.5) : values.map(value -> value);
    }

    private static Arbitrary<Object> scalars(ScalarType type) {
        Arbitrary<?> values = switch (type) {
            case INT8 -> FieldValues.int8s();
            case UINT8 -> FieldValues.uint8s();
            case INT16 -> FieldValues.int16s();
            case UINT16 -> FieldValues.uint16s();
            case INT32 -> FieldValues.int32s();
            case UINT32 -> FieldValues.uint32s();
            case INT64 -> FieldValues.int64s();
            case UINT64 -> FieldValues.uint64s();
            case FLOAT16 -> FieldValues.float16s();
            case FLOAT32 -> FieldValues.float32s();
            case FLOAT64 -> FieldValues.float64s();
        };

        return values.map(Object.class::cast);
    }

    private static Arbitrary<Object> arrays(ScalarType type) {
        Arbitrary<?> values = switch (type) {
            case INT8 -> FieldValues.int8Arrays();
            case UINT8 -> FieldValues.uint8Arrays();
            case INT16 -> FieldValues.int16Arrays();
            case UINT16 -> FieldValues.uint16Arrays();
            case INT32 -> FieldValues.int32Arrays();
            case UINT32 -> FieldValues.uint32Arrays();
            case INT64 -> FieldValues.int64Arrays();
            case UINT64 -> FieldValues.uint64Arrays();
            case FLOAT16 -> FieldValues.float16Arrays();
            case FLOAT32 -> FieldValues.float32Arrays();
            case FLOAT64 -> FieldValues.float64Arrays();
        };

        return values.map(Object.class::cast);
    }

    /** {@return a record of the type, of its components' values in order} */
    static Object construct(Class<?> recordType, List<? extends @Nullable Object> components) {
        var types = Arrays.stream(recordType.getRecordComponents())
            .map(RecordComponent::getType)
            .toArray(Class<?>[]::new);

        try {
            Constructor<?> constructor = recordType.getDeclaredConstructor(types);
            return constructor.newInstance(components.toArray());
        } catch (InvocationTargetException ex) {
            throw rethrown(ex);
        } catch (ReflectiveOperationException ex) {
            throw new IllegalStateException(ex);
        }
    }

    /** {@return the structs as the array of them that a {@code Fields} holds} */
    private static Object arrayOf(Class<?> structType, List<?> structs) {
        var array = (Object[]) java.lang.reflect.Array.newInstance(structType, structs.size());
        return structs.toArray(array);
    }

    // Describing what is written

    /** {@return the fields of a table, described from the record of its fields} */
    static List<FieldDescription> describe(Object record) {
        var descriptions = new ArrayList<FieldDescription>();
        for (var field : fieldsOf(record.getClass())) {
            descriptions.add(describe(field, invoke(field.accessor(), record)));
        }

        return descriptions;
    }

    @SuppressWarnings("unchecked") // A field's shape says what its value is
    private static FieldDescription describe(Field field, @Nullable Object value) {
        if (value == null) {
            return new AbsentField();
        }

        return switch (field.shape()) {
            case SCALAR -> new ScalarField(field.scalarType(), valueOf(field.scalarType(), value));
            case BOOL -> new BoolField((Boolean) value);
            case ARRAY -> new ArrayField(field.scalarType(), valuesOf(field.scalarType(), value));
            case BOOL_ARRAY -> boolArray((boolean[]) value);
            case STRING -> string((String) value);
            case STRING_VECTOR -> stringVector((List<String>) value);
            case STRUCT -> struct(scalarsOf(value));
            case STRUCT_ARRAY -> structArray(field.recordType(), List.of((Object[]) value));
            case TABLE -> field.table(describe(value));
            case VECTOR -> field.vector(
                ((List<Object>) value).stream().map(item -> field.item(describe(item))).toList()
            );
        };
    }

    /** {@return a scalar of the type as descriptions hold it, from the Java value of it} */
    private static long valueOf(ScalarType type, Object value) {
        return switch (type) {
            case FLOAT16 -> ScalarType.float16Bits((Float) value);
            case FLOAT32 -> Float.floatToRawIntBits((Float) value);
            case FLOAT64 -> Double.doubleToRawLongBits((Double) value);
            default -> ((Number) value).longValue();
        };
    }

    /** {@return an array of the type as descriptions hold it, from the Java array of it} */
    private static long[] valuesOf(ScalarType type, Object array) {
        return switch (array) {
            case byte[] values -> ScalarType.fromBytes(values);
            case short[] values -> ScalarType.fromShorts(values);
            case int[] values -> ScalarType.fromInts(values);
            case long[] values -> values.clone();
            case float[] values when type == ScalarType.FLOAT16 -> ScalarType.toFloat16Bits(values);
            case float[] values -> ScalarType.fromFloats(values);
            case double[] values -> ScalarType.fromDoubles(values);
            default -> throw new IllegalArgumentException(array + " isn't an array of scalars");
        };
    }

    /**
     * {@return the scalars of a struct in the order of their offsets}, a struct's within it in its
     * place, and a bool as the uint8 that stores it
     */
    static List<ScalarField> scalarsOf(Object struct) {
        var scalars = new ArrayList<ScalarField>();
        for (var field : fieldsOf(struct.getClass())) {
            var value = Objects.requireNonNull(invoke(field.accessor(), struct));
            switch (field.shape()) {
                case SCALAR -> scalars.add(new ScalarField(field.scalarType(), valueOf(field.scalarType(), value)));
                case BOOL -> scalars.add(new ScalarField(ScalarType.UINT8, (Boolean) value ? 1 : 0));
                case STRUCT -> scalars.addAll(scalarsOf(value));
                default -> throw new IllegalStateException(field + " isn't a field of a struct");
            }
        }

        return scalars;
    }

    /** {@return the types of a struct's scalars in the order of their offsets, as {@link #scalarsOf} gives them} */
    static List<ScalarType> structTypes(Class<?> structType) {
        var types = new ArrayList<ScalarType>();
        for (var field : fieldsOf(structType)) {
            switch (field.shape()) {
                case SCALAR -> types.add(field.scalarType());
                case BOOL -> types.add(ScalarType.UINT8);
                case STRUCT -> types.addAll(structTypes(field.recordType()));
                default -> throw new IllegalStateException(field + " isn't a field of a struct");
            }
        }

        return types;
    }

    private static StructArrayField structArray(Class<?> structType, List<?> structs) {
        var items = structs.stream()
            .map(struct -> scalarsOf(struct).stream().map(ScalarField::value).toList())
            .toList();
        return new StructArrayField(structTypes(structType), items);
    }

    // Reading what is written

    /**
     * {@return the fields of a table that its getters read from its reader}, with the items of
     * vectors, vectors of strings and arrays of structs read through their views in the order, and
     * the elements of each array read through its view too, which must hold the same
     *
     * @param fieldsType the {@code Fields} of the table, whose components name its getters
     */
    static List<FieldDescription> read(Object reader, Class<?> fieldsType, ViewOrder order) {
        var descriptions = new ArrayList<FieldDescription>();
        for (var field : fieldsOf(fieldsType)) {
            descriptions.add(read(reader, field, nameOf(reader.getClass()) + "." + field.name(), order));
        }

        return descriptions;
    }

    @SuppressWarnings("unchecked") // A field's shape says what its getter returns
    private static FieldDescription read(Object reader, Field field, String name, ViewOrder order) {
        var has = methodOf(reader, "has" + Character.toUpperCase(field.name().charAt(0)) + field.name().substring(1));
        if (has.isPresent() && !Boolean.TRUE.equals(invoke(has.get(), reader))) {
            return new AbsentField();
        }

        var value = invoke(getterOf(reader, field.name()), reader);
        switch (field.shape()) {
            case ARRAY, BOOL_ARRAY -> assertSameView(reader, field, name, value);
            default -> {}
        }
        if (value == null) {
            return new AbsentField();
        }

        return switch (field.shape()) {
            case SCALAR, BOOL, ARRAY, BOOL_ARRAY, STRING, STRUCT -> describe(field, value);
            case STRING_VECTOR -> stringVector(order.read((List<String>) value, name));
            case STRUCT_ARRAY -> structArray(field.recordType(), order.read((List<Object>) value, name));
            case TABLE -> field.table(read(value, field.recordType(), order));
            case VECTOR -> field.vector(
                order.read((List<Object>) value, name).stream()
                    .map(item -> field.item(read(item, field.recordType(), order)))
                    .toList()
            );
        };
    }

    /**
     * Asserts that the view of an array, which {@code <field>View()} returns, holds what its
     * getter returned, and is {@code null} exactly where it is
     */
    private static void assertSameView(Object reader, Field field, String name, @Nullable Object array) {
        var view = (Buffer) invoke(getterOf(reader, field.name() + "View"), reader);
        assertEquals(array == null, view == null, () -> name + "View() is null as " + name + "() is");
        if (array == null || view == null) {
            return;
        }

        if (field.shape() == Shape.BOOL_ARRAY) {
            var bytes = (ByteBuffer) view;
            var bools = new boolean[bytes.remaining()];
            for (int i = 0; i < bools.length; i++) {
                bools[i] = bytes.get(bytes.position() + i) != 0;
            }
            assertArrayEquals((boolean[]) array, bools, () -> name + "View()");
        } else {
            var type = field.scalarType();
            assertArrayEquals(valuesOf(type, array), type.fromView(view), () -> name + "View()");
        }
    }

    // Calling the generated code

    private static Method getterOf(Object reader, String name) {
        return methodOf(reader, name)
            .orElseThrow(() -> new IllegalStateException(nameOf(reader.getClass()) + " has no " + name + "()"));
    }

    private static Optional<Method> methodOf(Object target, String name) {
        try {
            return Optional.of(target.getClass().getMethod(name));
        } catch (NoSuchMethodException ignored) {
            return Optional.empty();
        }
    }

    /** {@return what the method returns}, rethrowing what it throws, such as a {@code DecodeException} */
    static @Nullable Object invoke(Method method, @Nullable Object target, Object... arguments) {
        try {
            return method.invoke(target, arguments);
        } catch (InvocationTargetException ex) {
            throw rethrown(ex);
        } catch (IllegalAccessException ex) {
            throw new IllegalStateException(ex);
        }
    }

    /** {@return the exception or error that generated code threw, to rethrow as it is} */
    static RuntimeException rethrown(InvocationTargetException ex) {
        var cause = ex.getCause();
        if (cause instanceof Error error) {
            throw error;
        }

        return cause instanceof RuntimeException exception ? exception : new IllegalStateException(cause);
    }

    // Views

    /** Ways to read a view's items: by index from the last, and in order through its iterator */
    enum ViewOrder {
        /**
         * As a reader that skips items would, after which the view has no item outside it, at
         * either end or far past them
         */
        FROM_LAST {
            @Override
            <T> List<T> read(List<T> view, String name) {
                var items = new ArrayList<T>(view.size());
                for (int i = view.size() - 1; i >= 0; i--) {
                    items.add(view.get(i));
                }

                for (int outside : new int[] {view.size(), -1, Integer.MAX_VALUE, Integer.MIN_VALUE}) {
                    assertThrows(
                        IndexOutOfBoundsException.class,
                        () -> view.get(outside),
                        () -> name + ": item " + outside
                    );
                }

                return items.reversed();
            }
        },
        /** In order, after which the iterator has no next item */
        ITERATED {
            @Override
            <T> List<T> read(List<T> view, String name) {
                var items = new ArrayList<T>(view.size());
                var iterator = view.iterator();
                while (iterator.hasNext()) {
                    items.add(iterator.next());
                }

                assertEquals(view.size(), items.size(), () -> name + ": the items iterated");
                assertThrows(NoSuchElementException.class, iterator::next, () -> name + ": the item after the last");
                return items;
            }
        };

        /** {@return the view's items, in order}, the view of {@code name}, which assertions name */
        abstract <T> List<T> read(List<T> view, String name);
    }
}
