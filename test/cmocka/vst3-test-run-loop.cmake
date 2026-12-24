# Run the same run-loop cases against the C++ and Rust hosts and compare them.
foreach(implementation IN ITEMS CPP RUST)
  execute_process(
    COMMAND "${${implementation}_LOOP}"
    RESULT_VARIABLE status
    OUTPUT_VARIABLE output
    ERROR_VARIABLE error
  )
  if(NOT status EQUAL 0)
    message(FATAL_ERROR "${implementation} VST3 run loop exit=${status}\n${output}\n${error}")
  endif()
  string(REGEX MATCHALL "VST3_RUN_LOOP [^\n]+" "${implementation}_results" "${output}")
  if(NOT "VST3_RUN_LOOP complete" IN_LIST "${implementation}_results")
    message(FATAL_ERROR "${implementation} VST3 run loop did not finish\n${output}\n${error}")
  endif()
endforeach()
if(NOT CPP_results STREQUAL RUST_results)
  message(FATAL_ERROR "The C++ and Rust run loops differ\n${CPP_results}\n${RUST_results}")
endif()
