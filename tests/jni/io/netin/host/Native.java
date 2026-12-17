package io.netin.host;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.nio.file.Path;
import java.security.SecureRandom;

// ABI fixture for the desktop build of the same JNI entry points as HostService.kt.
public class Native {
    static native boolean start(String home, String root, String bin, byte[] key, String setup, String device);
    static native void stop();

    public static void main(String[] args) throws Exception {
        System.load(Path.of("target/debug/libnetin.so").toAbsolutePath().toString());
        byte[] key = new byte[32];
        new SecureRandom().nextBytes(key);
        BufferedReader input = new BufferedReader(new InputStreamReader(System.in));
        String setup = input.readLine();
        String device = input.readLine();
        String cmd;
        while ((cmd=input.readLine())!=null) {
            if ("stop".equals(cmd)) {
                stop();
                System.out.println("stopped");
                break;
            }
            System.out.println(start(args[0]+"/state",args[0]+"/share",args[0]+"/bin",key,setup,device));
        }
    }
}

class Share {
    public static String dispatch(String input) {
        return "{\"ok\":true,\"items\":[]}";
    }
}
