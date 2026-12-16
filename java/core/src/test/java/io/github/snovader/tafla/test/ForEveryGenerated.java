package io.github.snovader.tafla.test;

import net.jqwik.api.lifecycle.*;
import net.jqwik.api.lifecycle.PropertyExecutionResult.Status;
import org.jspecify.annotations.Nullable;
import org.opentest4j.AssertionFailedError;

import java.util.*;

/**
 * Runs a property of {@link ForEveryMessage} or {@link ForEveryStruct} once for each message or
 * struct of the tables, with all the property's tries, its own edge cases and its own shrinking for
 * each, so that each gets as many cases as a property of its own would. jqwik has no parameterized
 * properties, and drawing the message as a parameter would share the tries among the messages.
 *
 * <p>The property fails if it fails for any of them, with the failure of the first, whose shrunk
 * sample and seed jqwik reports, named for it and for each other that failed, whose failures it
 * holds as suppressed. jqwik's database replays a failure's seed for each of them, generating
 * each one's own values from it, so a failure is found again where it was.</p>
 */
final class ForEveryGenerated implements AroundPropertyHook, ResolveParameterHook {
    /** The store of the message or struct whose tries the property is running */
    private static final String CURRENT = ForEveryGenerated.class.getName();

    /** {@return the message whose tries the property is running}, for its providers */
    static GeneratedMessage message() {
        return (GeneratedMessage) Store.get(CURRENT).get();
    }

    /** {@return the struct whose tries the property is running}, for its providers */
    static GeneratedStruct struct() {
        return (GeneratedStruct) Store.get(CURRENT).get();
    }

    @Override
    public PropertyExecutionResult aroundProperty(PropertyLifecycleContext context, PropertyExecutor property) {
        var entries = entriesOf(context);
        var current = Store.<Object>getOrCreate(CURRENT, Lifespan.PROPERTY, entries::getFirst);

        var failures = new LinkedHashMap<Object, PropertyExecutionResult>();
        PropertyExecutionResult last = null;
        for (var entry : entries) {
            current.update(previous -> entry);
            last = property.execute();
            if (last.status() != Status.SUCCESSFUL) {
                failures.put(entry, last);
            }
        }

        return failures.isEmpty() ? Objects.requireNonNull(last) : failed(failures);
    }

    private static List<?> entriesOf(PropertyLifecycleContext context) {
        if (context.findAnnotation(ForEveryStruct.class).isPresent()) {
            return GeneratedCode.STRUCTS;
        }

        var versionedOnly = context.findAnnotation(ForEveryMessage.class).orElseThrow().versioned();
        return GeneratedCode.MESSAGES.stream()
            .filter(message -> !versionedOnly || message.version().isPresent())
            .toList();
    }

    /** {@return the first failure, its error naming each that failed, and holding the others'} */
    private static PropertyExecutionResult failed(Map<Object, PropertyExecutionResult> failures) {
        var first = failures.entrySet().iterator().next();
        var others = failures.entrySet().stream().skip(1).toList();
        var cause = first.getValue().throwable().orElse(null);

        var message = first.getKey() + ": " + messageOf(cause);
        if (!others.isEmpty()) {
            var names = others.stream().map(other -> other.getKey().toString()).toList();
            message += " (and it failed for " + String.join(", ", names) + ")";
        }

        var error = new AssertionFailedError(message, cause);
        for (var other : others) {
            var thrown = other.getValue().throwable().orElse(null);
            error.addSuppressed(new AssertionFailedError(other.getKey() + ": " + messageOf(thrown), thrown));
        }

        return first.getValue().mapTo(first.getValue().status(), error);
    }

    private static String messageOf(@Nullable Throwable throwable) {
        return throwable == null ? "no exception" : String.valueOf(throwable.getMessage());
    }

    @Override
    public Optional<ParameterSupplier> resolve(ParameterResolutionContext parameter, LifecycleContext context) {
        var type = parameter.typeUsage().getRawType();
        if (type == GeneratedMessage.class || type == GeneratedStruct.class) {
            // jqwik resolves the parameters each time that the property runs, for each entry
            var entry = Store.get(CURRENT).get();
            return Optional.of(optionalTry -> entry);
        }

        return Optional.empty();
    }
}
