package io.github.snovader.tafla.test;

import io.github.snovader.tafla.test.FieldDescription.ScalarField;
import net.jqwik.api.Arbitrary;

import org.jspecify.annotations.Nullable;

import java.lang.reflect.Method;
import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.List;
import java.util.Objects;

/**
 * A struct of an example schema: the record that tafla-gen generates of it, with its size and
 * alignment, which reads it from bytes and from a view of them, and writes it, alone, from its
 * values, and in an array
 */
final class GeneratedStruct {
    private static final String GENERATED = "io.github.snovader.tafla.test.generated.";

    private final String name;
    private final Class<?> type;

    /**
     * @param name the schema's name and the struct's, such as {@code shapes.Sample}
     * @throws IllegalArgumentException if the schema generates no such struct
     */
    GeneratedStruct(String name) {
        this.name = name;
        try {
            this.type = Class.forName(GENERATED + name);
        } catch (ClassNotFoundException ex) {
            throw new IllegalArgumentException(name + " isn't generated", ex);
        }
    }

    String name() {
        return name;
    }

    /** {@return the generated record of the struct} */
    Class<?> type() {
        return type;
    }

    /** {@return its {@code SIZE}, its byte length} */
    int size() {
        return constant("SIZE");
    }

    /** {@return its {@code ALIGNMENT}, of an array of it} */
    int alignment() {
        return constant("ALIGNMENT");
    }

    private int constant(String constantName) {
        try {
            return type.getField(constantName).getInt(null);
        } catch (ReflectiveOperationException ex) {
            throw new IllegalStateException(ex);
        }
    }

    /** {@return the types of its scalars in the order of their offsets} */
    List<ScalarType> types() {
        return GeneratedFields.structTypes(type);
    }

    /** {@return arbitrary structs} */
    Arbitrary<Object> values() {
        return GeneratedFields.valuesOf(type, 0);
    }

    /** {@return the struct's scalars in the order of their offsets, a bool as the uint8 that stores it} */
    List<ScalarField> describe(Object struct) {
        return GeneratedFields.scalarsOf(struct);
    }

    /** {@return the struct at {@code offset} in the bytes} */
    Object read(byte[] bytes, int offset) {
        return Objects.requireNonNull(call(method("read", byte[].class, int.class), null, bytes, offset));
    }

    /** {@return the struct at {@code offset} in a little-endian view} */
    Object read(ByteBuffer view, int offset) {
        return Objects.requireNonNull(call(method("read", ByteBuffer.class, int.class), null, view, offset));
    }

    byte[] serialize(Object struct) {
        return (byte[]) Objects.requireNonNull(call(method("serialize"), struct));
    }

    byte[] serializeArray(List<?> structs) {
        var array = (Object[]) java.lang.reflect.Array.newInstance(type, structs.size());
        var serializeArray = method("serializeArray", array.getClass());
        return (byte[]) Objects.requireNonNull(call(serializeArray, null, (Object) structs.toArray(array)));
    }

    /** Writes the struct at {@code offset} in {@code bytes} */
    void write(Object struct, byte[] bytes, int offset) {
        call(method("write", byte[].class, int.class), struct, bytes, offset);
    }

    /** Writes a struct of the struct's values at {@code offset} in {@code bytes}, without the struct */
    void writeValues(Object struct, byte[] bytes, int offset) {
        var components = type.getRecordComponents();
        var parameterTypes = new ArrayList<Class<?>>(List.of(byte[].class, int.class));
        var arguments = new ArrayList<Object>(List.of(bytes, offset));
        for (var component : components) {
            parameterTypes.add(component.getType());
            arguments.add(call(component.getAccessor(), struct));
        }

        call(method("write", parameterTypes.toArray(Class<?>[]::new)), null, arguments.toArray());
    }

    private Method method(String methodName, Class<?>... parameterTypes) {
        try {
            return type.getMethod(methodName, parameterTypes);
        } catch (NoSuchMethodException ex) {
            throw new IllegalStateException(ex);
        }
    }

    /** {@return what the method returns}, {@code null} for a {@code write()} */
    private static @Nullable Object call(Method method, @Nullable Object target, Object... arguments) {
        return GeneratedFields.invoke(method, target, arguments);
    }

    @Override
    public String toString() {
        return name;
    }
}
