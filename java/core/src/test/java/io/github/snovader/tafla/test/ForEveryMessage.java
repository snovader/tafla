package io.github.snovader.tafla.test;

import net.jqwik.api.Property;
import net.jqwik.api.lifecycle.AddLifecycleHook;

import java.lang.annotation.*;

/**
 * A property of every message of {@link GeneratedCode#MESSAGES}, which runs all its tries for each
 * message in turn, as {@link ForEveryGenerated} describes. The property takes the message as a
 * {@link GeneratedMessage} parameter, and its providers find it with
 * {@link ForEveryGenerated#message()}.
 */
@Target(ElementType.METHOD)
@Retention(RetentionPolicy.RUNTIME)
@Property
@AddLifecycleHook(ForEveryGenerated.class)
@interface ForEveryMessage {
    /** {@return whether the property is of the versioned messages alone} */
    boolean versioned() default false;
}
