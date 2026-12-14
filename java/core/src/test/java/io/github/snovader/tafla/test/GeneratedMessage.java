package io.github.snovader.tafla.test;

import io.github.snovader.tafla.OffsetType;
import io.github.snovader.tafla.test.GeneratedFields.ViewOrder;
import net.jqwik.api.Arbitrary;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.util.List;
import java.util.OptionalLong;

/**
 * A message of an example schema, with the class that tafla-gen generates of it, which reads it
 * and writes it, and the offset type and the length in the header, or not, that its attributes
 * give it, which its code keeps private. Whether it's versioned, and in which versions, its
 * {@code FORMAT_VERSION} and {@code FIRST_VERSION} say, and its fields, its {@code Fields}.
 */
final class GeneratedMessage {
    private static final String GENERATED = "io.github.snovader.tafla.test.generated.";

    private final String name;
    private final Class<?> type;
    private final Class<?> fieldsType;
    private final LayoutDescription layout;
    private final OptionalLong version;
    private final OptionalLong firstVersion;

    /**
     * @param name the schema's name and the message's, such as {@code shapes.Point}
     * @throws IllegalArgumentException if the schema generates no such message
     */
    GeneratedMessage(String name, OffsetType offsetType, boolean sized) {
        this.name = name;
        this.type = classOf(GENERATED + name);
        this.fieldsType = classOf(type.getName() + "$Fields");
        this.version = constant(type, "FORMAT_VERSION");
        this.firstVersion = constant(type, "FIRST_VERSION");
        this.layout = new LayoutDescription(sized, version.isPresent(), offsetType);
    }

    private static Class<?> classOf(String name) {
        try {
            return Class.forName(name);
        } catch (ClassNotFoundException ex) {
            throw new IllegalArgumentException(name + " isn't generated", ex);
        }
    }

    private static OptionalLong constant(Class<?> type, String name) {
        try {
            return OptionalLong.of(type.getField(name).getLong(null));
        } catch (NoSuchFieldException ignored) {
            return OptionalLong.empty();
        } catch (IllegalAccessException ex) {
            throw new IllegalStateException(ex);
        }
    }

    String name() {
        return name;
    }

    /** {@return the generated class of the message} */
    Class<?> type() {
        return type;
    }

    LayoutDescription layout() {
        return layout;
    }

    /** {@return the version that it writes, the last that it reads, when it's versioned} */
    OptionalLong version() {
        return version;
    }

    /** {@return the first version that it reads, its own unless it reads a range of them} */
    long firstVersion() {
        return firstVersion.orElse(version.orElseThrow());
    }

    /** {@return whether it reads a range of versions, rather than its own alone} */
    boolean readsVersionRange() {
        return firstVersion.isPresent();
    }

    /** {@return the names of its fields, in the order of their offsets} */
    List<String> fieldNames() {
        return GeneratedFields.fieldsOf(fieldsType).stream().map(GeneratedFields.Field::name).toList();
    }

    /** {@return arbitrary records of its fields, which its {@code serialize()} takes} */
    Arbitrary<Object> fields() {
        return GeneratedFields.valuesOf(fieldsType, GeneratedFields.VECTOR_DEPTH);
    }

    /** {@return the record of its fields of these values, in the order of their offsets} */
    Object fieldsOf(Object... values) {
        return GeneratedFields.construct(fieldsType, List.of(values));
    }

    byte[] serialize(Object fields) {
        return (byte[]) call(method("serialize", fieldsType), fields);
    }

    int serializeInto(Object fields, byte[] bytes) {
        return (Integer) call(method("serializeInto", fieldsType, byte[].class), fields, bytes);
    }

    /** {@return the version in the header of the bytes} */
    long versionOf(byte[] bytes) {
        return (Long) call(method("versionOf", byte[].class), (Object) bytes);
    }

    /** {@return a reader of the bytes}, which checks the version of a versioned message */
    Object reader(byte[] bytes) {
        try {
            return type.getConstructor(byte[].class).newInstance((Object) bytes);
        } catch (InvocationTargetException ex) {
            throw GeneratedFields.rethrown(ex);
        } catch (ReflectiveOperationException ex) {
            throw new IllegalStateException(ex);
        }
    }

    /** {@return the fields that its getters read from the bytes}, with views read in the order */
    List<FieldDescription> read(byte[] bytes, ViewOrder order) {
        return GeneratedFields.read(reader(bytes), fieldsType, order);
    }

    /** {@return the table of its fields that it writes, in its own version} */
    TableDescription describe(Object fields) {
        var described = GeneratedFields.describe(fields);
        return new TableDescription(layout, version, described);
    }

    private Method method(String methodName, Class<?>... parameterTypes) {
        try {
            return type.getMethod(methodName, parameterTypes);
        } catch (NoSuchMethodException ex) {
            throw new IllegalStateException(ex);
        }
    }

    private static Object call(Method method, Object... arguments) {
        var result = GeneratedFields.invoke(method, null, arguments);
        if (result == null) {
            throw new IllegalStateException(method + " returned null");
        }

        return result;
    }

    @Override
    public String toString() {
        return name;
    }
}
